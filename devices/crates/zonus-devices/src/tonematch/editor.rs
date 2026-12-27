//! The tone match's editor (C++ `ToneMatchView`): LEARN REFERENCE and LEARN SOURCE, MATCH, CLEAR
//! and FORGET across the top; the two spectra heard (reference in the marker's colour, source in
//! orange) and the curve the bank achieves over them, with what to do next; seven knobs.
//!
//! The twenty-four captured differences have no knobs, as in C++: MATCH writes them (one gesture
//! group, one undo step), CLEAR sets them flat.

use zonus_device_sdk::EditorContext;
use zonus_device_ui::parts::{Palette, bold_text_in, text_in};
use zonus_ui::{
    Border, Button, LayoutCtx, PaintCtx, Point, Rect, Size, TextLayout, Ui, Widget, WidgetCtx,
};

use super::{
    AMOUNT, BANDS, FORGET, HI_FREQ, LEARN_REF, LEARN_SRC, LO_FREQ, MAX_BOOST, MAX_CUT, OUTPUT,
    REF_COUNT_SLOT, REF_SLOT, SMOOTH, SRC_COUNT_SLOT, SRC_SLOT, band_hz, capture, compensation,
    matched, response_db,
};
use crate::compressor::editor::db_label;
use crate::crossover::editor::ARM_ORANGE;
use crate::editor_kit::{KitApp, KitEditor, KnobItem, Layout, Picture, TopItem, percent_of};

const AXIS_LO: f32 = 20.0;
const AXIS_HI: f32 = 20_000.0;
const DB_TOP: f32 = 18.0;
const DB_FLOOR: f32 = -18.0;
const SPEC_TOP: f32 = -6.0;
const SPEC_FLOOR: f32 = -78.0;
pub const MATCH: u32 = 0;
pub const CLEAR: u32 = 1;
pub const FORGET_BUTTON: u32 = 2;

fn hz_label(v: f64) -> String {
    if v >= 1000.0 {
        format!("{:.1} kHz", v / 1000.0)
    } else {
        format!("{} Hz", v.round())
    }
}

fn smooth_label(v: f64) -> String {
    if v < 0.005 {
        "raw".into()
    } else {
        format!("{v:.2} oct")
    }
}

fn boost_label(v: f64) -> String {
    format!("+{v:.1} dB")
}

fn cut_label(v: f64) -> String {
    format!("-{v:.1} dB")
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
    size: (700, 400),
    top: &[
        TopItem::Switch {
            index: LEARN_REF,
            label: "LEARN REFERENCE",
            width: 146.0,
            tooltip: "Listen to the reference: the sidechain once it carries anything, this track \
                      until then, which is what makes a two-pass workflow work with no routing",
        },
        TopItem::Gap(5.0),
        TopItem::Switch {
            index: LEARN_SRC,
            label: "LEARN SOURCE",
            width: 124.0,
            tooltip: "Listen to what is on this track: the thing being matched",
        },
        TopItem::Gap(12.0),
        TopItem::Action {
            id: MATCH,
            label: "MATCH",
            width: 68.0,
            tooltip: "Write the difference between the two into the curve. The two are levelled \
                      against each other first, so a louder reference is not mistaken for a \
                      brighter one",
        },
        TopItem::Gap(5.0),
        TopItem::Action {
            id: CLEAR,
            label: "CLEAR",
            width: 62.0,
            tooltip: "The curve back to flat, as one undo step",
        },
        TopItem::Gap(5.0),
        TopItem::Action {
            id: FORGET_BUTTON,
            label: "FORGET",
            width: 68.0,
            tooltip: "Forget what has been heard, so the next learn starts from nothing",
        },
    ],
    controls: &[],
    controls_right: false,
    upper_knobs: &[],
    knobs: &[
        knob(AMOUNT, "AMOUNT", percent_of, false),
        knob(SMOOTH, "SMOOTH", smooth_label, false),
        knob(MAX_BOOST, "MAX BOOST", boost_label, false),
        knob(MAX_CUT, "MAX CUT", cut_label, false),
        knob(LO_FREQ, "LOW LIMIT", hz_label, false),
        knob(HI_FREQ, "HIGH LIMIT", hz_label, false),
        knob(OUTPUT, "OUTPUT", db_label, true),
    ],
    knob_inset: 3.0,
    margin: 10.0,
    meters: 2 * BANDS + 2,
};

pub static EDITOR: KitEditor<MatchView> = KitEditor {
    layout: &LAYOUT,
    hook: Some(after_update),
};

/// What was heard, from the device's metering.
pub fn heard(device: &EditorContext) -> ([f32; BANDS], [f32; BANDS], (bool, bool)) {
    (
        std::array::from_fn(|b| device.meter(REF_SLOT + b)),
        std::array::from_fn(|b| device.meter(SRC_SLOT + b)),
        (
            device.meter(REF_COUNT_SLOT) >= 1.0,
            device.meter(SRC_COUNT_SLOT) >= 1.0,
        ),
    )
}

/// MATCH, CLEAR and FORGET; MATCH only once both sides were heard.
fn after_update(app: &mut KitApp<MatchView>, ui: &mut Ui) {
    let (reference, source, both) = heard(&app.context);
    for id in app.take_pressed() {
        let values = match id {
            MATCH => capture(&reference, &source, both),
            CLEAR => Some([0.0; BANDS]),
            _ => {
                app.context.signal(FORGET);
                None
            }
        };
        if let Some(v) = values {
            let c = &app.context;
            (0..BANDS).for_each(|i| c.begin(matched(i)));
            (0..BANDS).for_each(|i| c.set(matched(i), f64::from(v[i])));
            (0..BANDS).for_each(|i| c.end(matched(i)));
        }
    }
    if let Some(id) = app.action_of(MATCH) {
        ui.with_widget::<Button, _>(id, |b, ctx| b.set_enabled(ctx, both.0 && both.1));
    }
}

pub struct MatchView {
    params: Vec<f64>,
    reference: [f32; BANDS],
    source: [f32; BANDS],
    heard: (bool, bool),
    rate: f64,
    comp: f32,
    labels: Vec<TextLayout>,
    scale: Vec<(TextLayout, f32)>,
    levels: Vec<(TextLayout, f32)>,
}

impl MatchView {
    /// The plot: the picture less the frequency scale under it and the level scale down its right.
    pub fn plot(size: Size) -> Rect {
        Rect::new(
            0.0,
            0.0,
            (size.w - 26.0).max(1.0),
            (size.h - 4.0 - 13.0).max(1.0),
        )
    }

    fn x_for(r: Rect, hz: f32) -> f32 {
        let t = (hz.clamp(AXIS_LO, AXIS_HI).log10() - AXIS_LO.log10())
            / (AXIS_HI.log10() - AXIS_LO.log10());
        r.x + t * r.w
    }

    fn y_for(r: Rect, db: f32) -> f32 {
        r.y + (DB_TOP - db) / (DB_TOP - DB_FLOOR) * r.h
    }

    fn spec_y(r: Rect, db: f32) -> f32 {
        r.y + ((SPEC_TOP - db) / (SPEC_TOP - SPEC_FLOOR)).clamp(0.0, 1.0) * r.h
    }

    pub fn heard(&self) -> (bool, bool) {
        self.heard
    }
}

impl Picture for MatchView {
    fn new(device: &EditorContext) -> Self {
        let rate = device.sample_rate().unwrap_or(48_000.0);
        Self {
            params: crate::gate::values_of(device),
            reference: [super::FLOOR_DB; BANDS],
            source: [super::FLOOR_DB; BANDS],
            heard: (false, false),
            rate,
            comp: compensation(rate),
            labels: Vec::new(),
            scale: Vec::new(),
            levels: Vec::new(),
        }
    }

    fn refresh(&mut self, ctx: &mut WidgetCtx, device: &EditorContext) {
        let now = crate::gate::values_of(device);
        let (r, s, h) = heard(device);
        if now != self.params || h != self.heard {
            self.params = now;
            self.heard = h;
            ctx.request_layout();
            ctx.request_paint();
        }
        if r != self.reference || s != self.source {
            self.reference = r;
            self.source = s;
            ctx.request_paint();
        }
        let rate = device.sample_rate().unwrap_or(48_000.0);
        if rate != self.rate {
            self.rate = rate;
            self.comp = compensation(rate);
            ctx.request_paint();
        }
    }
}

impl Widget for MatchView {
    fn theme_changed(&mut self, ctx: &mut WidgetCtx) {
        ctx.request_layout();
    }

    fn layout(&mut self, ctx: &mut LayoutCtx, _: Size) {
        let pal = Palette::of(ctx.theme());
        let (has_ref, has_src) = self.heard;
        let learning = self.params[LEARN_REF] >= 0.5 || self.params[LEARN_SRC] >= 0.5;
        let next = if learning {
            "listening..."
        } else if !has_ref {
            "learn the reference first"
        } else if !has_src {
            "now learn the source"
        } else {
            "press MATCH"
        };
        self.labels = vec![
            bold_text_in(
                ctx,
                if has_ref {
                    "reference"
                } else {
                    "reference: not heard yet"
                },
                9.0,
                pal.marker,
            ),
            bold_text_in(
                ctx,
                if has_src {
                    "source"
                } else {
                    "source: not heard yet"
                },
                9.0,
                ARM_ORANGE,
            ),
            bold_text_in(ctx, "match", 9.0, pal.accent),
            text_in(ctx, next, 8.5, pal.text_dim),
        ];
        self.scale = [100.0f32, 1000.0, 10_000.0]
            .iter()
            .map(|hz| {
                (
                    text_in(ctx, &hz_label(f64::from(*hz)), 8.5, pal.text_dim),
                    *hz,
                )
            })
            .collect();
        self.levels = [12.0f32, 0.0, -12.0]
            .iter()
            .map(|db| {
                (
                    text_in(ctx, &format!("{}", *db as i32), 8.5, pal.text_dim),
                    *db,
                )
            })
            .collect();
    }

    fn paint(&mut self, ctx: &mut PaintCtx) {
        let pal = Palette::of(ctx.theme());
        let r = Self::plot(ctx.size());
        ctx.fill(r, pal.well);
        for hz in [100.0f32, 1000.0, 10_000.0] {
            let x = Self::x_for(r, hz).floor();
            ctx.fill(Rect::new(x, r.y, 1.0, r.h), pal.divider.with_alpha(102));
        }
        for db in [12.0f32, 0.0, -12.0] {
            let y = Self::y_for(r, db).floor();
            let a = if db == 0.0 { 230 } else { 102 };
            ctx.fill(Rect::new(r.x, y, r.w, 1.0), pal.divider.with_alpha(a));
        }
        ctx.push_clip(r, 0.0);
        for (levels, on, colour) in [
            (&self.reference, self.heard.0, pal.marker),
            (&self.source, self.heard.1, ARM_ORANGE),
        ] {
            if !on {
                continue;
            }
            let pts: Vec<Point> = (0..BANDS)
                .map(|b| Point::new(Self::x_for(r, band_hz(b)), Self::spec_y(r, levels[b])))
                .collect();
            ctx.polyline(&pts, 1.4, colour.with_alpha(140));
        }
        let curve: Vec<Point> = (0..=r.w as usize)
            .step_by(2)
            .map(|px| {
                let t = px as f32 / r.w.max(1.0);
                let hz = 10f32.powf(AXIS_LO.log10() + t * (AXIS_HI.log10() - AXIS_LO.log10()));
                Point::new(
                    r.x + px as f32,
                    Self::y_for(r, response_db(&self.params, hz, self.rate, self.comp)),
                )
            })
            .collect();
        ctx.polyline(&curve, 3.6, pal.accent.with_alpha(64));
        ctx.polyline(&curve, 1.8, pal.accent);
        ctx.pop_clip();
        ctx.stroke(
            r,
            0.0,
            Border {
                width: 1.0,
                colour: pal.divider,
            },
        );
        for (t, hz) in &self.scale {
            let x = Self::x_for(r, *hz);
            ctx.text(
                t,
                Point::new((x - t.width() / 2.0).round(), r.y + r.h + 2.0),
            );
        }
        for (t, db) in &self.levels {
            ctx.text(
                t,
                Point::new(r.x + r.w + 3.0, (Self::y_for(r, *db) - 6.0).round()),
            );
        }
        if let [reference, source, matched, next] = &self.labels[..] {
            let y = r.y + 4.0;
            ctx.text(reference, Point::new(r.x + 6.0, y));
            ctx.text(source, Point::new(r.x + 156.0, y));
            ctx.text(matched, Point::new(r.x + 296.0, y));
            ctx.text(next, Point::new(r.x + r.w - 6.0 - next.width(), y));
        }
    }
}
