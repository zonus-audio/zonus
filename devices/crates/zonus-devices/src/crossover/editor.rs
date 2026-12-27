//! The crossover's editor (C++ `CrossoverView`): four buttons choose a half (LOW L, HIGH L, LOW R,
//! HIGH R) whose LEVEL and PAN the knobs edit; the plot draws the low and the high path's response
//! over what each half carries, the split a line to drag; the field below places each half by pan
//! (across) and level (down), a dot pulsing with what it carries, dragged to move it.
//!
//! The C++ taps the two halves on the audio thread. Here the halves' spectra are the input's
//! (the SDK's input ring, the mean of the channels as the C++ taps sum them) through each half's
//! own magnitude and level: the same picture, a linear filter's magnitude being what it does to a
//! spectrum, with nothing added to `process`.

use std::time::Instant;

use zonus_device_sdk::{EditorContext, InputWatch, OUTPUT_FRAMES};
use zonus_device_ui::parts::{Palette, bold_text_in, text_in};
use zonus_device_ui::spectrum::{Analyser, LogAxis};
use zonus_ui::{
    Border, Colour, CursorIcon, EventCtx, Knob, LayoutCtx, PaintCtx, Point, PointerButton,
    PointerEvent, PointerKind, Rect, Size, TextLayout, Ui, Widget, WidgetCtx,
};

use super::{
    FREQ, HALVES, Half, MAX_HZ, MIN_HZ, OUTPUT, SIGNAL_SLOT, crossover_hz, gain_to_db, level,
    lr_magnitude, pan, response_db,
};
use crate::compressor::editor::db_label;
use crate::editor_kit::{KitApp, KitEditor, KnobItem, Layout, Picture, PictureEdit};

const AXIS: LogAxis = LogAxis::new(20.0, 20_000.0);
const DB_TOP: f32 = 12.0;
const DB_FLOOR: f32 = -48.0;
const SPEC_TOP: f32 = 0.0;
const SPEC_FLOOR: f32 = -78.0;
const HEAD_H: f32 = 24.0;
/// Room for the frequency scale under the plot.
const SCALE_H: f32 = 13.0;
const FALL_DB_PER_SECOND: f32 = 45.0;

pub const ARM_ORANGE: Colour = Colour::rgb(0xFFA500);
pub const ACCENT_LIGHT: Colour = Colour::rgb(0xB4D2F0);
pub const MUTE: Colour = Colour::rgb(0xC87832);

/// Low halves warm, high halves bright (C++ `colourFor`).
pub fn colour_of(h: Half, pal: &Palette) -> Colour {
    match h {
        Half::LowLeft => ARM_ORANGE,
        Half::HighLeft => ACCENT_LIGHT,
        Half::LowRight => MUTE,
        Half::HighRight => pal.marker,
    }
}

pub fn hz_label(v: f64) -> String {
    if v >= 1000.0 {
        format!("{:.1} kHz", v / 1000.0)
    } else {
        format!("{} Hz", v.round())
    }
}

fn level_label(v: f64) -> String {
    if v <= -59.5 {
        "off".into()
    } else {
        db_label(v)
    }
}

/// The C++ `parts::panLabel`: "C" within 0.02 of the centre, else how far and to which side.
pub fn pan_label(v: f64) -> String {
    let v = v as f32;
    if v.abs() < 0.02 {
        return "C".into();
    }
    let side = if v < 0.0 { "L" } else { "R" };
    format!("{}{side}", (v.abs() * 100.0).round() as i32)
}

const fn knob(
    index: usize,
    caption: &'static str,
    format: fn(f64) -> String,
    bipolar: bool,
) -> KnobItem {
    KnobItem {
        index,
        caption,
        format,
        bipolar,
    }
}

static LAYOUT: Layout = Layout {
    size: (660, 400),
    top: &[],
    controls: &[],
    controls_right: false,
    knobs: &[
        knob(FREQ, "FREQUENCY", hz_label, false),
        knob(level(Half::LowLeft), "LEVEL", level_label, true),
        knob(pan(Half::LowLeft), "PAN", pan_label, true),
        knob(OUTPUT, "OUTPUT", db_label, true),
    ],
    upper_knobs: &[],
    knob_inset: 3.0,
    margin: 10.0,
    meters: 4,
};

pub static EDITOR: KitEditor<SplitView> = KitEditor {
    layout: &LAYOUT,
    hook: Some(after_update),
};

/// LEVEL and PAN follow the chosen half.
fn after_update(app: &mut KitApp<SplitView>, ui: &mut Ui) {
    let Some(probe) = app.probe() else { return };
    let h = ui
        .widget::<SplitView>(probe.picture)
        .map_or(Half::LowLeft, SplitView::selected);
    for (k, index) in [(1, level(h)), (2, pan(h))] {
        let Some(bound) = app.knobs.get_mut(k) else {
            continue;
        };
        if bound.index != index {
            bound.index = index;
            let value = app.context.value(index);
            bound.shown = value;
            let name = app.context.params()[index].name;
            ui.with_widget::<Knob, _>(bound.id, |w, ctx| {
                w.set_value(ctx, value);
                w.set_tooltip(ctx, name);
            });
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Drag {
    Line,
    Dot(Half),
}

/// The four buttons, the plot and the field.
pub struct SplitView {
    params: Vec<f64>,
    signal: [f32; 4],
    selected: Half,
    drag: Option<Drag>,
    rate: f64,
    _input: InputWatch,
    seen: u64,
    analysed: Option<Instant>,
    frames: Vec<f32>,
    input: Analyser,
    names: Vec<(TextLayout, TextLayout)>,
    scale: Vec<(TextLayout, f32)>,
    caption: Option<TextLayout>,
    field_caption: Option<TextLayout>,
    sides: Option<(TextLayout, TextLayout)>,
}

/// The parts of the picture: the four buttons' row, the plot, the field.
pub struct Areas {
    pub head: Rect,
    pub plot: Rect,
    pub field: Rect,
}

impl SplitView {
    pub fn areas(size: Size) -> Areas {
        let head = Rect::new(0.0, 0.0, size.w, HEAD_H);
        let below = HEAD_H + 6.0;
        // The C++ leaves 12 px above the knobs; the kit's row gap and the picture's margin are 8.
        let rest = (size.h - below - 4.0).max(1.0);
        let field_h = (rest / 3.0).max(70.0).min(rest);
        let field = Rect::new(0.0, size.h - 4.0 - field_h, size.w, field_h);
        let plot = Rect::new(0.0, below, size.w, (field.y - SCALE_H - below).max(1.0));
        Areas { head, plot, field }
    }

    /// Button `h` of the head row (C++: at most 86 px, at least 56, 4 apart).
    pub fn button(head: Rect, h: Half) -> Rect {
        let w = (head.w / 4.0 - 4.0).clamp(56.0, 86.0);
        Rect::new(
            head.x + h as usize as f32 * (w + 4.0),
            head.y + 1.0,
            w,
            head.h - 2.0,
        )
    }

    fn x_for(r: Rect, hz: f32) -> f32 {
        r.x + AXIS.proportion(hz.clamp(20.0, 20_000.0)) * r.w
    }

    fn hz_for(r: Rect, x: f32) -> f32 {
        AXIS.hz_at(((x - r.x) / r.w.max(1.0)).clamp(0.0, 1.0))
    }

    fn y_for(r: Rect, db: f32) -> f32 {
        r.y + (DB_TOP - db) / (DB_TOP - DB_FLOOR) * r.h
    }

    fn spec_y(r: Rect, db: f32) -> f32 {
        r.y + ((SPEC_TOP - db) / (SPEC_TOP - SPEC_FLOOR)).clamp(0.0, 1.0) * r.h
    }

    /// Where half `h` sits in the field: across by pan, down by level (+12 dB at the top, -60 at
    /// the bottom).
    pub fn dot(&self, field: Rect, h: Half) -> Point {
        let p = (self.params[pan(h)] as f32).clamp(-1.0, 1.0);
        let t = ((12.0 - self.params[level(h)] as f32) / 72.0).clamp(0.0, 1.0);
        Point::new(field.x + (p * 0.5 + 0.5) * field.w, field.y + t * field.h)
    }

    fn half_at(&self, field: Rect, at: Point) -> Option<Half> {
        let mut best = None;
        let mut best_d = 15.0f32;
        for h in HALVES {
            let d = self.dot(field, h);
            let dist = ((d.x - at.x).powi(2) + (d.y - at.y).powi(2)).sqrt();
            if dist < best_d {
                best_d = dist;
                best = Some(h);
            }
        }
        best
    }

    pub fn selected(&self) -> Half {
        self.selected
    }

    pub fn signal(&self) -> [f32; 4] {
        self.signal
    }

    fn set(ctx: &mut EventCtx, index: usize, value: f64) {
        ctx.submit(PictureEdit::Begin(index));
        ctx.submit(PictureEdit::Set(index, value));
        ctx.submit(PictureEdit::End(index));
    }

    fn drag_to(&self, ctx: &mut EventCtx, areas: &Areas, p: Point) {
        match self.drag {
            Some(Drag::Line) => {
                let hz = Self::hz_for(areas.plot, p.x).clamp(MIN_HZ, MAX_HZ);
                ctx.submit(PictureEdit::Set(FREQ, f64::from(hz)));
            }
            Some(Drag::Dot(h)) => {
                let f = areas.field;
                let pan_now = ((p.x - f.x) / f.w.max(1.0) * 2.0 - 1.0).clamp(-1.0, 1.0);
                let t = ((p.y - f.y) / f.h.max(1.0)).clamp(0.0, 1.0);
                Self::set(ctx, pan(h), f64::from(pan_now));
                Self::set(ctx, level(h), f64::from(12.0 - t * 72.0));
            }
            None => {}
        }
    }
}

impl Picture for SplitView {
    fn new(device: &EditorContext) -> Self {
        Self {
            params: crate::gate::values_of(device),
            signal: [0.0; 4],
            selected: Half::LowLeft,
            drag: None,
            rate: device.sample_rate().unwrap_or(48_000.0),
            _input: device.watch_input(),
            seen: 0,
            analysed: None,
            frames: vec![0.0; OUTPUT_FRAMES],
            input: Analyser::new(),
            names: Vec::new(),
            scale: Vec::new(),
            caption: None,
            field_caption: None,
            sides: None,
        }
    }

    fn refresh(&mut self, ctx: &mut WidgetCtx, device: &EditorContext) {
        let now = crate::gate::values_of(device);
        if now != self.params {
            self.params = now;
            ctx.request_layout();
            ctx.request_paint();
        }
        let signal: [f32; 4] = std::array::from_fn(|k| device.meter(SIGNAL_SLOT + k));
        if signal != self.signal {
            self.signal = signal;
            ctx.request_paint();
        }
        let written = device.input(&mut []);
        if written != self.seen {
            self.seen = written;
            device.input(&mut self.frames);
            let now = Instant::now();
            let fall = self
                .analysed
                .map_or(0.0, |t| now.duration_since(t).as_secs_f32().min(0.25))
                * FALL_DB_PER_SECOND;
            self.analysed = Some(now);
            self.input.update_falling(&self.frames, fall);
            self.rate = device.sample_rate().unwrap_or(48_000.0);
            ctx.request_paint();
        }
    }
}

impl Widget for SplitView {
    fn theme_changed(&mut self, ctx: &mut WidgetCtx) {
        ctx.request_layout();
    }

    fn on_pointer(&mut self, ctx: &mut EventCtx, e: &PointerEvent) {
        let (p, size) = (ctx.local(e.pos), ctx.size());
        let areas = Self::areas(size);
        match e.kind {
            PointerKind::Down(PointerButton::Primary) => {
                if let Some(h) = HALVES
                    .into_iter()
                    .find(|h| Self::button(areas.head, *h).contains(p))
                {
                    self.selected = h;
                    ctx.set_handled();
                    ctx.request_paint();
                    return;
                }
                if areas.plot.contains(p) {
                    self.drag = Some(Drag::Line);
                    ctx.submit(PictureEdit::Begin(FREQ));
                } else {
                    let near = Rect::new(
                        areas.field.x,
                        areas.field.y - 6.0,
                        areas.field.w,
                        areas.field.h + 12.0,
                    );
                    if near.contains(p)
                        && let Some(h) = self.half_at(areas.field, p)
                    {
                        self.selected = h;
                        self.drag = Some(Drag::Dot(h));
                    }
                }
                if self.drag.is_some() {
                    ctx.capture_pointer();
                    ctx.set_handled();
                    self.drag_to(ctx, &areas, p);
                    ctx.request_paint();
                }
            }
            PointerKind::Move => {
                if self.drag.is_some() {
                    self.drag_to(ctx, &areas, p);
                    ctx.set_handled();
                } else {
                    ctx.set_cursor(if areas.plot.contains(p) {
                        Some(CursorIcon::EwResize)
                    } else {
                        None
                    });
                }
            }
            PointerKind::Up(PointerButton::Primary) => {
                if let Some(d) = self.drag.take() {
                    ctx.release_pointer();
                    if d == Drag::Line {
                        ctx.submit(PictureEdit::End(FREQ));
                    }
                    ctx.set_handled();
                    ctx.request_paint();
                }
            }
            _ => {}
        }
    }

    fn layout(&mut self, ctx: &mut LayoutCtx, _: Size) {
        let pal = Palette::of(ctx.theme());
        self.names = HALVES
            .iter()
            .map(|h| {
                (
                    bold_text_in(ctx, h.name(), 10.5, pal.text),
                    bold_text_in(ctx, h.name(), 8.5, colour_of(*h, &pal)),
                )
            })
            .collect();
        self.scale = [100.0f32, 1000.0, 10_000.0]
            .iter()
            .map(|hz| {
                (
                    text_in(ctx, &hz_label(f64::from(*hz)), 8.5, pal.text_dim),
                    *hz,
                )
            })
            .collect();
        let fc = f64::from(crossover_hz(&self.params));
        self.caption = Some(bold_text_in(
            ctx,
            &format!("drag the line to move the split  {}", hz_label(fc)),
            9.0,
            pal.text_dim,
        ));
        self.field_caption = Some(bold_text_in(
            ctx,
            &format!("WHERE EACH HALF GOES  {}", self.selected.name()),
            9.0,
            pal.text_dim,
        ));
        self.sides = Some((
            bold_text_in(ctx, "L", 8.5, pal.text_dim),
            bold_text_in(ctx, "R", 8.5, pal.text_dim),
        ));
    }

    fn paint(&mut self, ctx: &mut PaintCtx) {
        let pal = Palette::of(ctx.theme());
        let areas = Self::areas(ctx.size());
        let frame = |ctx: &mut PaintCtx, r: Rect| {
            ctx.stroke(
                r,
                0.0,
                Border {
                    width: 1.0,
                    colour: pal.divider,
                },
            );
        };
        for h in HALVES {
            let b = Self::button(areas.head, h);
            let on = h == self.selected;
            if on {
                ctx.rounded(b, 3.0, colour_of(h, &pal));
            } else {
                ctx.rounded(b, 3.0, pal.well);
            }
            frame(ctx, b);
            if let Some((t, _)) = self.names.get(h as usize) {
                let at = Point::new(
                    (b.x + (b.w - t.width()) / 2.0).round(),
                    (b.y + (b.h - t.height()) / 2.0).round(),
                );
                ctx.text(t, at);
            }
        }

        let plot = areas.plot;
        ctx.fill(plot, pal.well);
        for hz in [100.0f32, 1000.0, 10_000.0] {
            let x = Self::x_for(plot, hz).floor();
            ctx.fill(
                Rect::new(x, plot.y, 1.0, plot.h),
                pal.divider.with_alpha(102),
            );
        }
        for db in [0.0f32, -12.0, -24.0, -36.0] {
            let y = Self::y_for(plot, db).floor();
            ctx.fill(
                Rect::new(plot.x, y, plot.w, 1.0),
                pal.divider.with_alpha(102),
            );
        }
        ctx.push_clip(plot, 0.0);
        // Each half's spectrum: the input through that half's own filter and level (the C++ taps
        // post-level, pre-pan, the left level of each pair).
        let fc = crossover_hz(&self.params);
        let bottom = plot.y + plot.h;
        for (high, colour, h) in [
            (false, ARM_ORANGE, Half::LowLeft),
            (true, ACCENT_LIGHT, Half::HighLeft),
        ] {
            let lvl = self.params[level(h)] as f32;
            for px in 0..=plot.w as usize {
                let x = plot.x + px as f32;
                let hz = Self::hz_for(plot, x);
                let db = self.input.level_db_at(hz, self.rate)
                    + gain_to_db(lr_magnitude(hz, fc, high), -120.0)
                    + lvl;
                let y = Self::spec_y(plot, db);
                if y < bottom {
                    ctx.fill(Rect::new(x, y, 1.0, bottom - y), colour.with_alpha(51));
                }
            }
        }
        for (high, colour) in [(false, ARM_ORANGE), (true, ACCENT_LIGHT)] {
            let pts: Vec<Point> = (0..=plot.w as usize)
                .step_by(2)
                .map(|px| {
                    let x = plot.x + px as f32;
                    let db = response_db(&self.params, Self::hz_for(plot, x), high);
                    Point::new(x, Self::y_for(plot, db))
                })
                .collect();
            ctx.polyline(&pts, 1.8, colour.with_alpha(230));
        }
        let fx = Self::x_for(plot, fc);
        ctx.fill(
            Rect::new(fx.floor(), plot.y, 1.0, plot.h),
            pal.text.with_alpha(179),
        );
        handle(
            ctx,
            Point::new(fx, plot.y + 10.0),
            self.drag == Some(Drag::Line),
            pal.text,
            5.0,
        );
        ctx.pop_clip();
        frame(ctx, plot);
        if let Some(t) = &self.caption {
            ctx.text(t, Point::new(plot.x + 6.0, plot.y + 4.0));
        }
        for (t, hz) in &self.scale {
            let x = Self::x_for(plot, *hz);
            ctx.text(t, Point::new((x - t.width() / 2.0).round(), bottom + 2.0));
        }

        let field = areas.field;
        ctx.fill(field, pal.well);
        let cx = (field.x + field.w / 2.0).floor();
        ctx.fill(Rect::new(cx, field.y, 1.0, field.h), pal.divider);
        let zero = (field.y + field.h / 6.0).floor();
        ctx.fill(Rect::new(field.x, zero, field.w, 1.0), pal.divider);
        for h in HALVES {
            let p = self.dot(field, h);
            let c = colour_of(h, &pal);
            let off = self.params[level(h)] <= -59.5;
            let sig = ((gain_to_db(self.signal[h as usize], -60.0) + 60.0) / 60.0).clamp(0.0, 1.0);
            if sig > 0.0 {
                let rad = 8.0 + sig * 14.0;
                ctx.rounded(
                    Rect::new(p.x - rad, p.y - rad, rad * 2.0, rad * 2.0),
                    rad,
                    c.with_alpha((255.0 * (0.10 + 0.28 * sig)) as u8),
                );
            }
            let chosen = h == self.selected;
            let c = c.with_alpha(if off { 77 } else { 255 });
            handle(ctx, p, chosen, c, if chosen { 7.0 } else { 5.5 });
            if let Some((_, t)) = self.names.get(h as usize) {
                ctx.text(
                    t,
                    Point::new((p.x - t.width() / 2.0).round(), (p.y - 19.0).round()),
                );
            }
        }
        frame(ctx, field);
        if let Some((l, r)) = &self.sides {
            let y = field.y + field.h - 3.0 - l.height();
            ctx.text(l, Point::new(field.x + 5.0, y));
            ctx.text(r, Point::new(field.x + field.w - 5.0 - r.width(), y));
        }
        if let Some(t) = &self.field_caption {
            ctx.text(t, Point::new(field.x + 6.0, field.y + 4.0));
        }
    }
}

/// A grab dot (C++ `plot::drawHandle`): filled while held, a ring otherwise.
pub fn handle(ctx: &mut PaintCtx, c: Point, active: bool, colour: Colour, r: f32) {
    let rect = Rect::new(c.x - r, c.y - r, 2.0 * r, 2.0 * r);
    if active {
        ctx.rounded(rect, r, colour);
    } else {
        ctx.rounded(rect, r, colour.with_alpha(51));
        ctx.stroke(rect, r, Border { width: 1.5, colour });
    }
}
