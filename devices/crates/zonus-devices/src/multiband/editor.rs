//! The multiband's editor (C++ `MultibandView`): the input spectrum filled and the output's over it,
//! each band's region tinted (the chosen one more), its gain reduction hanging from the top and its
//! threshold a line; the dividers between bands with their frequencies. Click a band to choose it
//! (the six knobs then edit it), drag a divider for its frequency, a threshold line for the
//! threshold; Cmd-click empty space to add a band, Cmd-click a divider to remove it. The detector's
//! high pass, SC EXT and SC LISTEN are the device's.

use std::time::Instant;

use zonus_device_sdk::{EditorContext, InputWatch, OUTPUT_FRAMES, OutputWatch};
use zonus_device_ui::parts::{Palette, bold_text_in, text_in};
use zonus_device_ui::spectrum::{Analyser, LogAxis};
use zonus_ui::{
    Border, Colour, CursorIcon, EventCtx, Knob, LayoutCtx, PaintCtx, Point, PointerButton,
    PointerEvent, PointerKind, Rect, Size, TextLayout, Ui, Widget, WidgetCtx,
};

use super::{
    ATT, FREQ, GAIN, GR_SLOT, MAX_BANDS, ON, RAT, REL, SC_EXT, SC_FREQ, SC_LISTEN, THR,
    active_order, param,
};
use crate::compressor::editor::{db_label, ms_label, ratio_label};
use crate::dynamics::detector;
use crate::editor_kit::{KitApp, KitEditor, KnobItem, Layout, Picture, PictureEdit, TopItem};

const AXIS: LogAxis = LogAxis::new(20.0, 20_000.0);
const DB_TOP: f32 = 6.0;
const DB_BOTTOM: f32 = -60.0;
const SPEC_TOP: f32 = 0.0;
const SPEC_FLOOR: f32 = -96.0;
const HIT_PX: f32 = 6.0;
const FREQ_AXIS_H: f32 = 15.0;
const DB_AXIS_W: f32 = 34.0;
const FALL_DB_PER_SECOND: f32 = 45.0;
/// The bands' colours (`accent`, `play`, `armOrange`, `soloYellow`, `danger`).
const BAND_COLOURS: [Colour; MAX_BANDS] = [
    Colour::rgb(0x4DA3FF),
    Colour::rgb(0x3FC46A),
    Colour::rgb(0xE8833A),
    Colour::rgb(0xE8C547),
    Colour::rgb(0xE05A4F),
];

/// A frequency as every label of the editor writes it.
pub fn hz_label(v: f64) -> String {
    if v >= 10_000.0 {
        format!("{} kHz", (v / 1000.0).round())
    } else if v >= 1000.0 {
        format!("{:.1} kHz", v / 1000.0)
    } else {
        format!("{} Hz", v.round())
    }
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

/// The band knobs, bound to band 1 when built; the hook moves them to the chosen band.
const BAND_KNOBS: [(usize, &str); 6] = [
    (FREQ, "FREQ"),
    (THR, "THRESH"),
    (RAT, "RATIO"),
    (ATT, "ATTACK"),
    (REL, "RELEASE"),
    (GAIN, "GAIN"),
];

static LAYOUT: Layout = Layout {
    size: (680, 378),
    top: &[],
    controls: &[
        TopItem::Switch {
            index: SC_EXT,
            label: "SC Ext",
            width: 70.0,
            tooltip: "Detect from the sidechain input instead of the signal passing through",
        },
        TopItem::Gap(4.0),
        TopItem::Switch {
            index: SC_LISTEN,
            label: "SC Listen",
            width: 86.0,
            tooltip: "Monitor what the detector hears, so you can set the high-pass by ear",
        },
    ],
    controls_right: true,
    knobs: &[
        knob(FREQ, "FREQ", hz_label, false),
        knob(THR, "THRESH", db_label, false),
        knob(RAT, "RATIO", ratio_label, false),
        knob(ATT, "ATTACK", ms_label, false),
        knob(REL, "RELEASE", ms_label, false),
        knob(GAIN, "GAIN", db_label, true),
        knob(SC_FREQ, "SC HP", detector::hz_label, false),
    ],
    upper_knobs: &[],
    knob_inset: 4.0,
    margin: 10.0,
    meters: MAX_BANDS,
};

pub static EDITOR: KitEditor<BandsView> = KitEditor {
    layout: &LAYOUT,
    hook: Some(after_update),
};

/// The six band knobs follow the chosen band.
fn after_update(app: &mut KitApp<BandsView>, ui: &mut Ui) {
    let Some(probe) = app.probe() else { return };
    let selected = ui
        .widget::<BandsView>(probe.picture)
        .map_or(0, BandsView::selected);
    for (k, (what, _)) in BAND_KNOBS.iter().enumerate() {
        let index = param(selected, *what);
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
    Divider(usize),
    Threshold(usize),
}

pub struct BandsView {
    params: Vec<f64>,
    gr: [f32; MAX_BANDS],
    selected: usize,
    drag: Option<Drag>,
    rate: f64,
    _input: InputWatch,
    _output: OutputWatch,
    seen: (u64, u64),
    analysed: Option<Instant>,
    frames: (Vec<f32>, Vec<f32>),
    input: Analyser,
    output: Analyser,
    db_labels: Vec<(TextLayout, f32)>,
    hz_labels: Vec<(TextLayout, f32)>,
    divider_labels: Vec<TextLayout>,
    numbers: Vec<TextLayout>,
    hint: Option<TextLayout>,
    banner: Option<(TextLayout, bool)>,
}

impl BandsView {
    fn graph(size: Size) -> Rect {
        Rect::new(
            0.0,
            0.0,
            (size.w - DB_AXIS_W).max(1.0),
            (size.h - FREQ_AXIS_H - 24.0).max(1.0),
        )
    }

    fn x_for(g: Rect, hz: f32) -> f32 {
        g.x + AXIS.proportion(hz) * g.w
    }

    fn hz_for(g: Rect, x: f32) -> f32 {
        AXIS.hz_at(((x - g.x) / g.w.max(1.0)).clamp(0.0, 1.0))
    }

    fn y_for(g: Rect, db: f32) -> f32 {
        g.y + (DB_TOP - db.clamp(DB_BOTTOM, DB_TOP)) / (DB_TOP - DB_BOTTOM) * g.h
    }

    fn db_for(g: Rect, y: f32) -> f32 {
        DB_TOP - ((y - g.y) / g.h.max(1.0)).clamp(0.0, 1.0) * (DB_TOP - DB_BOTTOM)
    }

    fn at(&self, k: usize) -> f32 {
        self.params.get(k).copied().unwrap_or(0.0) as f32
    }

    fn order(&self) -> Vec<usize> {
        let (o, m) = active_order(&self.params);
        o[..m].to_vec()
    }

    /// Each active band's slot and its region's left and right edges.
    fn regions(&self, g: Rect) -> Vec<(usize, f32, f32)> {
        let order = self.order();
        let m = order.len();
        (0..m)
            .map(|k| {
                let x0 = if k == 0 {
                    g.x
                } else {
                    Self::x_for(g, self.at(param(order[k], FREQ)))
                };
                let x1 = if k == m - 1 {
                    g.x + g.w
                } else {
                    Self::x_for(g, self.at(param(order[k + 1], FREQ)))
                };
                (order[k], x0, x1)
            })
            .collect()
    }

    fn divider_at(&self, g: Rect, p: Point) -> Option<usize> {
        self.order()
            .into_iter()
            .skip(1)
            .find(|s| (p.x - Self::x_for(g, self.at(param(*s, FREQ)))).abs() < HIT_PX)
    }

    fn band_at(&self, g: Rect, p: Point) -> Option<usize> {
        self.regions(g)
            .into_iter()
            .find(|(_, x0, x1)| p.x >= *x0 && p.x < *x1)
            .map(|(s, ..)| s)
    }

    fn threshold_at(&self, g: Rect, p: Point) -> Option<usize> {
        self.band_at(g, p)
            .filter(|s| (p.y - Self::y_for(g, self.at(param(*s, THR)))).abs() < HIT_PX + 3.0)
    }

    pub fn selected(&self) -> usize {
        self.selected
    }

    /// The slots on, in frequency order.
    pub fn bands(&self) -> Vec<usize> {
        self.order()
    }

    pub fn gain_reduction(&self) -> [f32; MAX_BANDS] {
        self.gr
    }

    fn edit(ctx: &mut EventCtx, index: usize, value: f64) {
        ctx.submit(PictureEdit::Begin(index));
        ctx.submit(PictureEdit::Set(index, value));
        ctx.submit(PictureEdit::End(index));
    }
}

impl Picture for BandsView {
    fn new(device: &EditorContext) -> Self {
        Self {
            params: crate::gate::values_of(device),
            gr: [0.0; MAX_BANDS],
            selected: 0,
            drag: None,
            rate: device.sample_rate().unwrap_or(48_000.0),
            _input: device.watch_input(),
            _output: device.watch_output(),
            seen: (0, 0),
            analysed: None,
            frames: (vec![0.0; OUTPUT_FRAMES], vec![0.0; OUTPUT_FRAMES]),
            input: Analyser::new(),
            output: Analyser::new(),
            db_labels: Vec::new(),
            hz_labels: Vec::new(),
            divider_labels: Vec::new(),
            numbers: Vec::new(),
            hint: None,
            banner: None,
        }
    }

    fn refresh(&mut self, ctx: &mut WidgetCtx, device: &EditorContext) {
        let now = crate::gate::values_of(device);
        if now != self.params {
            self.params = now;
            ctx.request_layout();
            ctx.request_paint();
        }
        let gr: [f32; MAX_BANDS] = std::array::from_fn(|b| device.meter(GR_SLOT + b));
        if gr != self.gr {
            self.gr = gr;
            ctx.request_paint();
        }
        let rings = (device.input(&mut []), device.output(&mut []));
        if rings != self.seen {
            self.seen = rings;
            device.input(&mut self.frames.0);
            device.output(&mut self.frames.1);
            let now = Instant::now();
            let fall = self
                .analysed
                .map_or(0.0, |t| now.duration_since(t).as_secs_f32().min(0.25))
                * FALL_DB_PER_SECOND;
            self.analysed = Some(now);
            self.input.update_falling(&self.frames.0, fall);
            self.output.update_falling(&self.frames.1, fall);
            self.rate = device.sample_rate().unwrap_or(48_000.0);
            ctx.request_paint();
        }
    }
}

impl Widget for BandsView {
    fn theme_changed(&mut self, ctx: &mut WidgetCtx) {
        ctx.request_layout();
    }

    fn on_pointer(&mut self, ctx: &mut EventCtx, e: &PointerEvent) {
        let (p, size) = (ctx.local(e.pos), ctx.size());
        let g = Self::graph(size);
        match e.kind {
            PointerKind::Down(PointerButton::Primary) if g.contains(p) => {
                ctx.set_handled();
                if e.modifiers.command() {
                    if let Some(slot) = self.divider_at(g, p) {
                        Self::edit(ctx, param(slot, ON), 0.0);
                        if self.selected == slot {
                            self.selected = 0;
                        }
                    } else if let Some(free) =
                        (0..MAX_BANDS).find(|b| self.at(param(*b, ON)) <= 0.5)
                    {
                        Self::edit(ctx, param(free, FREQ), f64::from(Self::hz_for(g, p.x)));
                        Self::edit(ctx, param(free, ON), 1.0);
                        self.selected = free;
                    }
                    ctx.request_paint();
                    return;
                }
                if let Some(slot) = self.divider_at(g, p) {
                    self.drag = Some(Drag::Divider(slot));
                    ctx.submit(PictureEdit::Begin(param(slot, FREQ)));
                } else if let Some(slot) = self.band_at(g, p) {
                    self.selected = slot;
                    if self.threshold_at(g, p) == Some(slot) {
                        self.drag = Some(Drag::Threshold(slot));
                        ctx.submit(PictureEdit::Begin(param(slot, THR)));
                    }
                    ctx.request_paint();
                }
                if self.drag.is_some() {
                    ctx.capture_pointer();
                }
            }
            PointerKind::Move => match self.drag {
                Some(Drag::Divider(slot)) => {
                    let hz = Self::hz_for(g, p.x).clamp(20.0, 20_000.0);
                    ctx.submit(PictureEdit::Set(param(slot, FREQ), f64::from(hz)));
                    ctx.set_handled();
                }
                Some(Drag::Threshold(slot)) => {
                    let db = Self::db_for(g, p.y).clamp(-60.0, 0.0);
                    ctx.submit(PictureEdit::Set(param(slot, THR), f64::from(db)));
                    ctx.set_handled();
                }
                None => ctx.set_cursor(if self.divider_at(g, p).is_some() {
                    Some(CursorIcon::EwResize)
                } else if self.threshold_at(g, p).is_some() {
                    Some(CursorIcon::NsResize)
                } else {
                    None
                }),
            },
            PointerKind::Up(PointerButton::Primary) => {
                if let Some(d) = self.drag.take() {
                    ctx.release_pointer();
                    let index = match d {
                        Drag::Divider(s) => param(s, FREQ),
                        Drag::Threshold(s) => param(s, THR),
                    };
                    ctx.submit(PictureEdit::End(index));
                    ctx.set_handled();
                }
            }
            _ => {}
        }
    }

    fn layout(&mut self, ctx: &mut LayoutCtx, _: Size) {
        let pal = Palette::of(ctx.theme());
        self.db_labels = [0.0f32, -12.0, -24.0, -36.0, -48.0]
            .iter()
            .map(|db| {
                (
                    text_in(ctx, &format!("{}", *db as i32), 10.0, pal.text_dim),
                    *db,
                )
            })
            .collect();
        self.db_labels
            .push((text_in(ctx, "dB", 10.0, pal.text_dim), f32::NAN));
        self.hz_labels = [20.0f32, 100.0, 1000.0, 10_000.0, 20_000.0]
            .iter()
            .map(|hz| {
                (
                    text_in(ctx, &hz_label(f64::from(*hz)), 10.0, pal.text_dim),
                    *hz,
                )
            })
            .collect();
        self.divider_labels = self
            .order()
            .iter()
            .skip(1)
            .map(|s| {
                bold_text_in(
                    ctx,
                    &hz_label(f64::from(self.at(param(*s, FREQ)))),
                    10.0,
                    pal.text,
                )
            })
            .collect();
        self.numbers = (1..=MAX_BANDS)
            .map(|k| bold_text_in(ctx, &k.to_string(), 10.5, pal.text_dim))
            .collect();
        self.hint = Some(text_in(
            ctx,
            "\u{2318}-click empty space to add a band  \u{b7}  \u{2318}-click a divider to remove",
            10.0,
            pal.text_dim,
        ));
        let (listen, ext) = (self.at(SC_LISTEN) >= 0.5, self.at(SC_EXT) >= 0.5);
        self.banner = (listen || ext).then(|| {
            let text = if listen {
                "SIDECHAIN LISTEN \u{2014} monitoring the detector, not the output"
            } else {
                "EXTERNAL SIDECHAIN \u{2014} the detector is listening to another track"
            };
            (bold_text_in(ctx, text, 10.5, pal.panel), listen)
        });
    }

    fn paint(&mut self, ctx: &mut PaintCtx) {
        let pal = Palette::of(ctx.theme());
        let size = ctx.size();
        let g = Self::graph(size);
        ctx.fill(g, pal.well);
        // The spectra: the analyser's own scale over the graph's height.
        let spec_y =
            |db: f32| g.y + ((SPEC_TOP - db) / (SPEC_TOP - SPEC_FLOOR)).clamp(0.0, 1.0) * g.h;
        let mut out = Vec::new();
        for px in 0..=g.w as usize {
            let x = g.x + px as f32;
            let hz = Self::hz_for(g, x);
            let yi = spec_y(self.input.level_db_at(hz, self.rate));
            if yi < g.y + g.h {
                ctx.fill(
                    Rect::new(x, yi, 1.0, g.y + g.h - yi),
                    pal.faint.with_alpha(56),
                );
            }
            out.push(Point::new(
                x,
                spec_y(self.output.level_db_at(hz, self.rate)),
            ));
        }
        ctx.polyline(&out, 1.0, Colour::rgb(0x4CC38A).with_alpha(140));
        ctx.stroke(
            g,
            0.0,
            Border {
                width: 1.0,
                colour: pal.divider,
            },
        );
        for (k, (slot, x0, x1)) in self.regions(g).into_iter().enumerate() {
            let c = BAND_COLOURS[slot];
            let tint = if slot == self.selected { 36 } else { 15 };
            ctx.fill(Rect::new(x0, g.y, x1 - x0, g.h), c.with_alpha(tint));
            let gr_bottom = Self::y_for(g, self.gr[slot]);
            ctx.fill(
                Rect::new(x0 + 2.0, g.y, (x1 - x0 - 4.0).max(0.0), gr_bottom - g.y),
                c.with_alpha(128),
            );
            let ty = Self::y_for(g, self.at(param(slot, THR)));
            let w = if slot == self.selected { 2.2 } else { 1.4 };
            ctx.fill(
                Rect::new(x0 + 2.0, ty - w / 2.0, (x1 - x0 - 4.0).max(0.0), w),
                c,
            );
            if let Some(t) = self.numbers.get(k) {
                ctx.text(t, Point::new(x0 + 3.0, g.y + 2.0));
            }
        }
        let mut row_right = [f32::MIN; 3];
        for (k, slot) in self.order().iter().enumerate().skip(1) {
            let x = Self::x_for(g, self.at(param(*slot, FREQ)));
            ctx.fill(Rect::new(x.round(), g.y, 1.0, g.h), pal.text_dim);
            let Some(t) = self.divider_labels.get(k - 1) else {
                continue;
            };
            let w = 54.0;
            let left = if x + w + 4.0 > g.x + g.w {
                x - w - 3.0
            } else {
                x + 3.0
            };
            let row = (0..3).find(|r| left > row_right[*r] + 2.0).unwrap_or(2);
            row_right[row] = left + w;
            let plate = Rect::new(left, g.y + 16.0 + row as f32 * 13.0, w, 12.0);
            ctx.fill(plate, pal.panel.with_alpha(204));
            ctx.text(
                t,
                Point::new(plate.x + 2.0, plate.y + (plate.h - t.height()) / 2.0),
            );
        }
        for (t, db) in &self.db_labels {
            if db.is_nan() {
                ctx.text(t, Point::new(g.x + g.w + 5.0, g.y + 1.0));
                continue;
            }
            let y = Self::y_for(g, *db).round();
            ctx.fill(Rect::new(g.x, y, g.w, 1.0), pal.divider.with_alpha(153));
            ctx.fill(Rect::new(g.x + g.w, y, 3.0, 1.0), pal.text_dim);
            ctx.text(t, Point::new(g.x + g.w + 5.0, y - t.height() / 2.0));
        }
        for hz in [100.0, 1000.0, 10_000.0] {
            let x = Self::x_for(g, hz).round();
            ctx.fill(Rect::new(x, g.y, 1.0, g.h), pal.divider.with_alpha(153));
        }
        let axis_y = g.y + g.h;
        for (t, hz) in &self.hz_labels {
            let x = Self::x_for(g, *hz);
            ctx.fill(Rect::new(x.round(), axis_y, 1.0, 3.0), pal.text_dim);
            let left = if *hz <= 20.0 {
                x
            } else if *hz >= 20_000.0 {
                x - t.width()
            } else {
                x - t.width() / 2.0
            };
            ctx.text(t, Point::new(left.round(), axis_y + 3.0));
        }
        if let Some(t) = &self.hint {
            ctx.text(t, Point::new(0.0, size.h - 12.0 - t.height() / 2.0));
        }
        if let Some((b, listening)) = &self.banner {
            let band = Rect::new(g.x + 1.0, g.y + 1.0, g.w - 2.0, 16.0);
            let c = if *listening {
                pal.accent.with_alpha(191)
            } else {
                pal.marker.with_alpha(179)
            };
            ctx.fill(band, c);
            ctx.text(
                b,
                Point::new(
                    (band.x + (band.w - b.width()) / 2.0).round(),
                    (band.y + (band.h - b.height()) / 2.0).round(),
                ),
            );
        }
    }
}
