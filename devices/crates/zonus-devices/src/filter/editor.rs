//! The filter's editor (C++ `FilterView`): the sweep source and the shape across the top, the
//! response at the cutoff where it is now (the device's metering), the swept range shaded and the
//! live cutoff marked; nine knobs, the ones the source does not use dimmed.
//!
//! Beyond the C++ view, which left the detector's three parameters to nothing: SC EXT and SC LISTEN
//! in a row under the plot and SC HP as a tenth knob, so every parameter has a control (the port
//! plan's definition of done).

use zonus_device_sdk::EditorContext;
use zonus_device_ui::parts::{Palette, bold_text_in, text_in};
use zonus_ui::{Knob, LayoutCtx, PaintCtx, Point, Rect, Size, TextLayout, Ui, Widget, WidgetCtx};

use super::{
    ATTACK, CUTOFF, CUTOFF_SLOT, MIX, PEDAL, RANGE, RATE, RELEASE, RESO, SC_EXT, SC_FREQ,
    SC_LISTEN, SENS, SHAPE, SHAPES, SOURCE, SOURCES, Shape, Source, resonance_to_q, shape_of,
    source_of,
};
use crate::compressor::gain_to_db;
use crate::dynamics::detector;
use crate::editor_kit::{
    KitApp, KitEditor, KnobItem, Layout, Picture, TopItem, hertz_2, percent_of,
};

const AXIS_LO: f32 = 40.0;
const AXIS_HI: f32 = 18_000.0;
const TOP_DB: f32 = 18.0;
const FLOOR_DB: f32 = -36.0;

pub fn hz_label(v: f64) -> String {
    if v >= 10_000.0 {
        format!("{} kHz", (v / 1000.0).round())
    } else if v >= 1000.0 {
        format!("{:.1} kHz", v / 1000.0)
    } else {
        format!("{} Hz", v.round())
    }
}

fn range_label(v: f64) -> String {
    if v < 0.05 {
        "off".into()
    } else {
        format!("{v:.1} oct")
    }
}

fn pedal_label(v: f64) -> String {
    if v < 0.005 {
        "heel".into()
    } else if v > 0.995 {
        "toe".into()
    } else {
        percent_of(v)
    }
}

fn sens_label(v: f64) -> String {
    format!("{} dB", v.round())
}

pub fn attack_label(v: f64) -> String {
    if v < 10.0 {
        format!("{v:.1} ms")
    } else {
        format!("{} ms", v.round())
    }
}

pub fn release_label(v: f64) -> String {
    format!("{} ms", v.round())
}

const fn knob(index: usize, caption: &'static str, format: fn(f64) -> String) -> KnobItem {
    KnobItem {
        index,
        caption,
        format,
        bipolar: false,
    }
}

static LAYOUT: Layout = Layout {
    size: (710, 272),
    top: &[
        TopItem::Combo {
            index: SOURCE,
            labels: &SOURCES,
            width: 110.0,
            tooltip: "What moves the cutoff. Manual is the knob, and the pedal from there up by the \
                      range. Envelope is the auto-wah - it follows the signal's own level, or \
                      another track's through the sidechain",
        },
        TopItem::Gap(6.0),
        TopItem::Combo {
            index: SHAPE,
            labels: &SHAPES,
            width: 110.0,
            tooltip: "Band pass is the wah: a peak that sweeps, with everything either side of it \
                      falling away",
        },
    ],
    controls: &[
        TopItem::Switch {
            index: SC_EXT,
            label: "SC EXT",
            width: 70.0,
            tooltip: "Follow the sidechain input's level instead of the signal passing through \
                      (the envelope source only)",
        },
        TopItem::Gap(4.0),
        TopItem::Switch {
            index: SC_LISTEN,
            label: "SC LISTEN",
            width: 86.0,
            tooltip: "Monitor what the detector hears, so you can set the high-pass by ear",
        },
    ],
    controls_right: true,
    knobs: &[
        knob(CUTOFF, "CUTOFF", hz_label),
        knob(RESO, "RESO", percent_of),
        knob(RANGE, "RANGE", range_label),
        knob(PEDAL, "PEDAL", pedal_label),
        knob(SENS, "SENS", sens_label),
        knob(super::ATTACK, "ATTACK", attack_label),
        knob(RELEASE, "RELEASE", release_label),
        knob(RATE, "RATE", hertz_2),
        knob(MIX, "MIX", percent_of),
        knob(SC_FREQ, "SC HP", detector::hz_label),
    ],
    upper_knobs: &[],
    knob_inset: 3.0,
    margin: 10.0,
    meters: 1,
};

pub static EDITOR: KitEditor<ResponseView> = KitEditor {
    layout: &LAYOUT,
    hook: Some(after_update),
};

/// The knobs the source does not use are dimmed (C++ `refreshEnablement`).
fn after_update(app: &mut KitApp<ResponseView>, ui: &mut Ui) {
    let src = source_of(app.context.value(SOURCE));
    let env = src == Source::Envelope;
    for (index, on) in [
        (PEDAL, src == Source::Manual),
        (SENS, env),
        (ATTACK, env),
        (RELEASE, env),
        (RATE, src == Source::Lfo),
        (SC_FREQ, env),
    ] {
        if let Some(id) = app.knob_of(index) {
            ui.with_widget::<Knob, _>(id, |k, ctx| k.set_enabled(ctx, on));
        }
    }
}

/// The analytic second-order response at `hz` for a cutoff `fc` (what the C++ view draws).
pub fn response_db(shape: Shape, reso: f32, hz: f32, fc: f32) -> f32 {
    let w = hz / fc.max(1.0);
    let q = resonance_to_q(reso);
    let w2 = w * w;
    let denom = ((1.0 - w2) * (1.0 - w2) + (w / q) * (w / q)).sqrt();
    let mag = match shape {
        Shape::LowPass => 1.0 / denom,
        Shape::HighPass => w2 / denom,
        Shape::BandPass => (w / q) / denom,
    };
    gain_to_db(mag, -60.0)
}

pub struct ResponseView {
    shape: Shape,
    reso: f32,
    base: f32,
    span: f32,
    live: f32,
    scale: Vec<(TextLayout, f32)>,
    live_label: Option<TextLayout>,
}

impl ResponseView {
    fn x_for(r: Rect, hz: f32) -> f32 {
        let t = (hz.clamp(AXIS_LO, AXIS_HI).log10() - AXIS_LO.log10())
            / (AXIS_HI.log10() - AXIS_LO.log10());
        r.x + t * r.w
    }

    fn y_for(r: Rect, db: f32) -> f32 {
        r.y + ((TOP_DB - db) / (TOP_DB - FLOOR_DB)).clamp(0.0, 1.0) * r.h
    }

    /// Where the cutoff is drawn: the device's now, the knob before it has run.
    pub fn live_hz(&self) -> f32 {
        if self.live > 0.0 {
            self.live
        } else {
            self.base
        }
    }

    fn read(&mut self, device: &EditorContext) -> bool {
        let before = (self.shape, self.reso, self.base, self.span, self.live);
        self.shape = shape_of(device.value(SHAPE));
        self.reso = device.value(RESO) as f32;
        self.base = device.value(CUTOFF) as f32;
        self.span = device.value(RANGE) as f32;
        let now = device.meter(CUTOFF_SLOT);
        if (now - self.live).abs() > 0.5 {
            self.live = now;
        }
        before != (self.shape, self.reso, self.base, self.span, self.live)
    }
}

impl Picture for ResponseView {
    fn new(device: &EditorContext) -> Self {
        let mut v = Self {
            shape: Shape::BandPass,
            reso: 0.0,
            base: 300.0,
            span: 0.0,
            live: 0.0,
            scale: Vec::new(),
            live_label: None,
        };
        v.read(device);
        v
    }

    fn refresh(&mut self, ctx: &mut WidgetCtx, device: &EditorContext) {
        if self.read(device) {
            ctx.request_layout();
            ctx.request_paint();
        }
    }
}

impl Widget for ResponseView {
    fn theme_changed(&mut self, ctx: &mut WidgetCtx) {
        ctx.request_layout();
    }

    fn layout(&mut self, ctx: &mut LayoutCtx, _: Size) {
        let pal = Palette::of(ctx.theme());
        self.scale = [100.0f32, 1000.0, 10_000.0]
            .iter()
            .map(|hz| {
                (
                    text_in(ctx, &hz_label(f64::from(*hz)), 8.5, pal.text_dim),
                    *hz,
                )
            })
            .collect();
        self.live_label = Some(bold_text_in(
            ctx,
            &hz_label(f64::from(self.live_hz())),
            9.5,
            pal.text,
        ));
    }

    fn paint(&mut self, ctx: &mut PaintCtx) {
        let pal = Palette::of(ctx.theme());
        let size = ctx.size();
        let r = Rect::new(0.0, 0.0, size.w, size.h);
        ctx.fill(r, pal.well);
        for db in [12.0f32, 0.0, -12.0, -24.0] {
            let y = Self::y_for(r, db).floor();
            ctx.fill(Rect::new(r.x, y, r.w, 1.0), pal.divider.with_alpha(128));
        }
        for hz in [100.0f32, 1000.0, 10_000.0] {
            let x = Self::x_for(r, hz).floor();
            ctx.fill(Rect::new(x, r.y, 1.0, r.h), pal.divider.with_alpha(128));
        }
        if self.span > 0.01 {
            let x0 = Self::x_for(r, self.base);
            let x1 = Self::x_for(r, self.base * 2.0f32.powf(self.span));
            ctx.fill(Rect::new(x0, r.y, x1 - x0, r.h), pal.accent.with_alpha(26));
        }
        let live = self.live_hz();
        let curve: Vec<Point> = (0..=r.w as usize)
            .map(|px| {
                let t = px as f32 / r.w.max(1.0);
                let hz = 10f32.powf(AXIS_LO.log10() + t * (AXIS_HI.log10() - AXIS_LO.log10()));
                let db = response_db(self.shape, self.reso, hz, live);
                Point::new(r.x + px as f32, Self::y_for(r, db))
            })
            .collect();
        ctx.polyline(&curve, 1.8, pal.accent);
        let lx = Self::x_for(r, live).floor();
        ctx.fill(Rect::new(lx, r.y, 1.0, r.h), pal.marker.with_alpha(204));
        ctx.stroke(
            r,
            0.0,
            zonus_ui::Border {
                width: 1.0,
                colour: pal.divider,
            },
        );
        for (t, hz) in &self.scale {
            let x = Self::x_for(r, *hz);
            ctx.text(
                t,
                Point::new((x - t.width() / 2.0).round(), r.y + r.h - 13.0),
            );
        }
        if let Some(t) = &self.live_label {
            ctx.text(t, Point::new(r.x + r.w - 6.0 - t.width(), r.y + 4.0));
        }
    }
}
