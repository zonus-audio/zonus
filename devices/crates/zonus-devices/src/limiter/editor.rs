//! The limiter's editor (C++ `LimiterView`): a scrolling history of the input (filled) and the
//! output (a line) against the ceiling, the zone above it shaded; drag the ceiling line for the
//! ceiling, anywhere else for the input gain. Beside it the gain-reduction meter, under it the
//! output's peak and the latency the look-ahead reports, then the look-ahead list and LINK, and
//! three knobs.

use zonus_device_sdk::EditorContext;
use zonus_device_ui::gain_reduction::GainReductionMeter;
use zonus_device_ui::parts::{Palette, bold_text_in, text_in};
use zonus_ui::{
    Border, Colour, CursorIcon, EventCtx, LayoutCtx, PaintCtx, Point, PointerButton, PointerEvent,
    PointerKind, Rect, Size, TextLayout, Widget, WidgetCtx,
};

use super::{
    CEILING, HISTORY, HISTORY_SLOT, INPUT, LATENCY_SLOT, LINK, LOOK, LOOK_LABELS, OUT_PEAK_SLOT,
    RELEASE, lookahead_ms,
};
use crate::compressor::editor::{db_label, ms_label};
use crate::editor_kit::{KitEditor, KnobItem, Layout, Picture, PictureEdit, TopItem};

const TOP_DB: f32 = 6.0;
const FLOOR_DB: f32 = -42.0;
const GRAB_PX: f32 = 5.0;
const METER_W: f32 = 26.0;
const GAP: f32 = 8.0;
const READOUT_H: f32 = 18.0;
/// The danger colour where a theme has none (`theme::danger`).
const DANGER: Colour = Colour::rgb(0xE05A4F);
/// The output line (`theme::meterLow`).
const OUT_LINE: Colour = Colour::rgb(0x4CC38A);

static LAYOUT: Layout = Layout {
    size: (600, 318),
    top: &[],
    controls: &[
        TopItem::Combo {
            index: LOOK,
            labels: &LOOK_LABELS,
            width: 86.0,
            tooltip: "How far ahead it sees a peak coming - and therefore the latency it reports. \
                      Longer is smoother and lets a low-frequency peak be caught without \
                      distortion; shorter keeps the track's own timing tighter",
        },
        TopItem::Gap(6.0),
        TopItem::Switch {
            index: LINK,
            label: "LINK",
            width: 54.0,
            tooltip: "Work both channels by the louder of the two. Unlinked, a peak on one side \
                      ducks only that side, which moves the stereo image - right for two unrelated \
                      mono sources on one track, wrong for a mix",
        },
    ],
    controls_right: false,
    knobs: &[
        KnobItem {
            index: INPUT,
            caption: "INPUT",
            format: db_label,
            bipolar: false,
        },
        KnobItem {
            index: CEILING,
            caption: "CEILING",
            format: db_label,
            bipolar: false,
        },
        KnobItem {
            index: RELEASE,
            caption: "RELEASE",
            format: ms_label,
            bipolar: false,
        },
    ],
    upper_knobs: &[],
    knob_inset: 2.0,
    margin: 8.0,
    meters: HISTORY_SLOT + 3 * HISTORY,
};

pub static EDITOR: KitEditor<HistoryView> = KitEditor {
    layout: &LAYOUT,
    hook: None,
};

#[derive(Clone, Copy, Debug, PartialEq)]
enum Drag {
    Ceiling,
    /// The input gain when the drag began, and the pointer's y then.
    Input(f32, f32),
}

/// The history, the ceiling, the meter and the read-out.
pub struct HistoryView {
    /// (input dB, output dB) per column, oldest first.
    shown: Vec<(f32, f32)>,
    ceiling: f32,
    input: f32,
    look_ms: f32,
    latency: u32,
    out_peak: f32,
    meter: GainReductionMeter,
    drag: Option<Drag>,
    grid: Vec<(TextLayout, f32)>,
    ceiling_label: Option<TextLayout>,
    hint: Option<TextLayout>,
    peak_text: Option<TextLayout>,
    latency_text: Option<TextLayout>,
}

impl HistoryView {
    fn areas(size: Size) -> (Rect, Rect, Rect) {
        let readout = Rect::new(0.0, size.h - READOUT_H, size.w, READOUT_H);
        let h = (size.h - READOUT_H - GAP).max(1.0);
        let meter = Rect::new(size.w - METER_W, 0.0, METER_W, h);
        let history = Rect::new(0.0, 0.0, (size.w - METER_W - GAP).max(1.0), h);
        (history, meter, readout)
    }

    fn y_for(area: Rect, db: f32) -> f32 {
        area.y + ((TOP_DB - db) / (TOP_DB - FLOOR_DB)).clamp(0.0, 1.0) * area.h
    }

    fn db_for(area: Rect, y: f32) -> f32 {
        TOP_DB - ((y - area.y) / area.h.max(1.0)).clamp(0.0, 1.0) * (TOP_DB - FLOOR_DB)
    }

    fn over_ceiling(&self, size: Size, p: Point) -> bool {
        let (area, ..) = Self::areas(size);
        area.contains(p) && (p.y - Self::y_for(area, self.ceiling)).abs() <= GRAB_PX
    }

    /// The columns shown, oldest first: (input dB, output dB).
    pub fn shown(&self) -> &[(f32, f32)] {
        &self.shown
    }

    pub fn readout(&self) -> (f32, u32) {
        (self.out_peak, self.latency)
    }

    /// Where the ceiling line is in a picture of `size`.
    pub fn ceiling_y(&self, size: Size) -> f32 {
        Self::y_for(Self::areas(size).0, self.ceiling)
    }
}

impl Picture for HistoryView {
    fn new(device: &EditorContext) -> Self {
        Self {
            shown: vec![(-100.0, -100.0); HISTORY],
            ceiling: device.value(CEILING) as f32,
            input: device.value(INPUT) as f32,
            look_ms: lookahead_ms(device.value(LOOK)),
            latency: 0,
            out_peak: -100.0,
            meter: GainReductionMeter::new(24.0),
            drag: None,
            grid: Vec::new(),
            ceiling_label: None,
            hint: None,
            peak_text: None,
            latency_text: None,
        }
    }

    fn refresh(&mut self, ctx: &mut WidgetCtx, device: &EditorContext) {
        let write = device.meter(super::HISTORY_WRITE_SLOT) as usize % HISTORY;
        let fresh: Vec<(f32, f32)> = (0..HISTORY)
            .map(|i| {
                let k = HISTORY_SLOT + 3 * ((write + i) % HISTORY);
                let (a, b) = (device.meter(k), device.meter(k + 1));
                // A slot never written reads 0: nothing has been heard there yet.
                if a == 0.0 && b == 0.0 && device.meter(k + 2) == 0.0 {
                    (-100.0, -100.0)
                } else {
                    (a, b)
                }
            })
            .collect();
        if fresh
            .iter()
            .zip(&self.shown)
            .any(|(f, s)| (f.0 - s.0).abs() > 0.05 || (f.1 - s.1).abs() > 0.05)
        {
            self.shown = fresh;
            ctx.request_paint();
        }
        let now = (
            device.value(CEILING) as f32,
            device.value(INPUT) as f32,
            lookahead_ms(device.value(LOOK)),
            device.meter(LATENCY_SLOT) as u32,
            device.meter(OUT_PEAK_SLOT),
        );
        if now
            != (
                self.ceiling,
                self.input,
                self.look_ms,
                self.latency,
                self.out_peak,
            )
        {
            (
                self.ceiling,
                self.input,
                self.look_ms,
                self.latency,
                self.out_peak,
            ) = now;
            ctx.request_layout();
            ctx.request_paint();
        }
        if self.meter.refresh(device) {
            ctx.request_paint();
        }
    }

    fn busy(&self) -> bool {
        self.meter.busy()
    }
}

impl Widget for HistoryView {
    fn theme_changed(&mut self, ctx: &mut WidgetCtx) {
        ctx.request_layout();
    }

    fn on_pointer(&mut self, ctx: &mut EventCtx, e: &PointerEvent) {
        let (p, size) = (ctx.local(e.pos), ctx.size());
        let (area, ..) = Self::areas(size);
        match e.kind {
            PointerKind::Down(PointerButton::Primary) if area.contains(p) => {
                let (drag, index) = if self.over_ceiling(size, p) {
                    (Drag::Ceiling, CEILING)
                } else {
                    (Drag::Input(self.input, p.y), INPUT)
                };
                self.drag = Some(drag);
                ctx.capture_pointer();
                ctx.submit(PictureEdit::Begin(index));
                ctx.set_handled();
                ctx.request_paint();
            }
            PointerKind::Move => match self.drag {
                Some(Drag::Ceiling) => {
                    let v = Self::db_for(area, p.y).clamp(-24.0, 0.0);
                    ctx.submit(PictureEdit::Set(CEILING, f64::from(v)));
                    ctx.set_handled();
                }
                Some(Drag::Input(start, y0)) => {
                    let per_px = (TOP_DB - FLOOR_DB) / area.h.max(1.0);
                    let v = (start + (y0 - p.y) * per_px).clamp(0.0, 24.0);
                    ctx.submit(PictureEdit::Set(INPUT, f64::from(v)));
                    ctx.set_handled();
                }
                None => ctx.set_cursor(if self.over_ceiling(size, p) {
                    Some(CursorIcon::NsResize)
                } else if area.contains(p) {
                    Some(CursorIcon::Grab)
                } else {
                    None
                }),
            },
            PointerKind::Up(PointerButton::Primary) => {
                if let Some(d) = self.drag.take() {
                    ctx.release_pointer();
                    let index = if d == Drag::Ceiling { CEILING } else { INPUT };
                    ctx.submit(PictureEdit::End(index));
                    ctx.set_handled();
                    ctx.request_paint();
                }
            }
            _ => {}
        }
    }

    fn layout(&mut self, ctx: &mut LayoutCtx, _: Size) {
        let pal = Palette::of(ctx.theme());
        self.grid = [0.0f32, -6.0, -12.0, -24.0, -36.0]
            .iter()
            .map(|db| {
                (
                    text_in(ctx, &format!("{}", db.round() as i32), 10.0, pal.text_dim),
                    *db,
                )
            })
            .collect();
        let ceiling_colour = if self.drag == Some(Drag::Ceiling) {
            pal.text
        } else {
            DANGER
        };
        self.ceiling_label = Some(bold_text_in(
            ctx,
            &format!("CEILING {:.1}", self.ceiling),
            10.0,
            ceiling_colour,
        ));
        self.hint = Some(bold_text_in(
            ctx,
            "drag the ceiling  \u{b7}  drag elsewhere for input gain",
            10.0,
            pal.text_dim,
        ));
        let over = self.out_peak > self.ceiling + 0.05;
        let peak = if self.out_peak <= -99.0 {
            "out  --".to_owned()
        } else {
            format!("out  {:.1} dB", self.out_peak)
        };
        self.peak_text = Some(bold_text_in(
            ctx,
            &peak,
            11.0,
            if over { DANGER } else { pal.text },
        ));
        self.latency_text = Some(text_in(
            ctx,
            &format!(
                "{:.1} ms look-ahead  \u{b7}  {} samples of latency, reported",
                self.look_ms, self.latency
            ),
            10.0,
            pal.text_dim,
        ));
        self.meter.layout(ctx);
    }

    fn paint(&mut self, ctx: &mut PaintCtx) {
        let pal = Palette::of(ctx.theme());
        let size = ctx.size();
        let (area, meter, readout) = Self::areas(size);
        ctx.fill(area, pal.well);
        let right = area.x + area.w;
        for (t, db) in &self.grid {
            let y = Self::y_for(area, *db).round();
            ctx.fill(Rect::new(area.x, y, area.w, 1.0), pal.divider);
            ctx.text(t, Point::new(right - 2.0 - t.width(), y - t.height() / 2.0));
        }
        let w = area.w / (HISTORY - 1) as f32;
        let bottom = area.y + area.h;
        let faint = pal.faint.with_alpha(77);
        let mut out = Vec::with_capacity(HISTORY);
        for (i, (inp, o)) in self.shown.iter().enumerate() {
            let x = area.x + i as f32 * w;
            let yi = Self::y_for(area, *inp);
            if yi < bottom {
                ctx.fill(Rect::new(x, yi, w.max(1.0), bottom - yi), faint);
            }
            out.push(Point::new(x, Self::y_for(area, *o)));
        }
        ctx.polyline(&out, 1.2, OUT_LINE.with_alpha(217));
        let cy = Self::y_for(area, self.ceiling);
        ctx.fill(
            Rect::new(area.x, area.y, area.w, cy - area.y),
            DANGER.with_alpha(41),
        );
        let dragging = self.drag == Some(Drag::Ceiling);
        ctx.fill(
            Rect::new(area.x, cy - 0.8, area.w, if dragging { 2.4 } else { 1.6 }),
            if dragging { pal.text } else { DANGER },
        );
        if let Some(t) = &self.ceiling_label {
            ctx.text(t, Point::new(area.x + 5.0, cy - 2.0 - t.height()));
        }
        ctx.stroke(
            area,
            0.0,
            Border {
                width: 1.0,
                colour: pal.divider,
            },
        );
        if let Some(t) = &self.hint {
            ctx.text(t, Point::new(area.x + 5.0, bottom - t.height() - 2.0));
        }
        if let Some(t) = &self.peak_text {
            ctx.text(
                t,
                Point::new(readout.x, readout.y + (readout.h - t.height()) / 2.0),
            );
        }
        if let Some(t) = &self.latency_text {
            ctx.text(
                t,
                Point::new(
                    readout.x + readout.w - t.width(),
                    readout.y + (readout.h - t.height()) / 2.0,
                ),
            );
        }
        self.meter.paint(ctx, meter, &pal);
    }
}
