//! The saturator's editor (C++ `SaturationView`): the transfer shape in a square plot, input across
//! against output up, from the same function the audio runs (shape, drive and auto gain), with the
//! span the signal is using shaded and dotted on the curve; the unity line under it; a read-out of
//! what auto gain takes off and what the oversampling costs in delay; below it the character, the
//! oversampling and AUTO; and four knobs. Not draggable, as in the C++: a wavefolder's output is
//! not monotonic in drive, so the knobs edit and the plot explains.

use zonus_device_sdk::EditorContext;
use zonus_device_ui::parts::{Palette, bold_text_in, text_in};
use zonus_ui::{Border, LayoutCtx, PaintCtx, Point, Rect, Size, TextLayout, Widget, WidgetCtx};

use super::{
    AUTO_GAIN, BIAS, CHARACTER, CHARACTERS, DRIVE, FACTORS, LATENCY_SLOT, MIX, OS, OUTPUT,
    PEAK_SLOT, auto_gain, curve_at, stages,
};
use crate::compressor::editor::db_label;
use crate::editor_kit::{KitEditor, KnobItem, Layout, Picture, TopItem, percent_of};

/// A little past full scale on both axes, so the curve's flat top shows.
const AXIS_MAX: f32 = 1.5;
/// Below this input peak there is no span worth shading.
const QUIET_PEAK: f32 = 0.004;
/// The least move of the input peak that is redrawn (C++ 0.002).
const PEAK_STEP: f32 = 0.002;

fn bias_label(v: f64) -> String {
    format!("{v:.2}")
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
    size: (580, 330),
    top: &[],
    // C++: the character 96 px and the oversampling 72 px at the left, AUTO 64 px at the right,
    // of the 564 px the margins leave.
    controls: &[
        TopItem::Combo {
            index: CHARACTER,
            labels: &CHARACTERS,
            width: 96.0,
            tooltip: "Gentle to harsh: Tape is smooth and symmetric, Tube leans one way so it adds \
                      even harmonics, Overdrive stays clean until it doesn't, Diode has a hard \
                      knee, Distortion is a true hard clip, Fuzz clips lopsided, and Fold turns \
                      back on itself instead of flattening",
        },
        TopItem::Gap(4.0),
        TopItem::Combo {
            index: OS,
            labels: &FACTORS,
            width: 72.0,
            tooltip: "Runs the shape at a stretched rate so its harmonics do not fold back as \
                      aliasing. Off is a sound too - and cheaper",
        },
        TopItem::Gap(328.0),
        TopItem::Switch {
            index: AUTO_GAIN,
            label: "AUTO",
            width: 64.0,
            tooltip: "Match the level at a reference amplitude, so turning the drive up is a \
                      change of character rather than a change of loudness",
        },
    ],
    controls_right: false,
    knobs: &[
        knob(DRIVE, "DRIVE", db_label, false),
        knob(BIAS, "BIAS", bias_label, true),
        knob(MIX, "MIX", percent_of, false),
        knob(OUTPUT, "OUTPUT", db_label, true),
    ],
    upper_knobs: &[],
    knob_inset: 2.0,
    margin: 8.0,
    meters: 2,
};

pub static EDITOR: KitEditor<CurveView> = KitEditor {
    layout: &LAYOUT,
    hook: None,
};

/// The transfer curve and the span the signal uses.
pub struct CurveView {
    params: Vec<f64>,
    peak: f32,
    latency: u32,
    readout: String,
    labels: Option<(TextLayout, TextLayout, TextLayout)>,
}

impl CurveView {
    /// The square plot, centred in `size` (C++ `withSizeKeepingCentre (side, side)`).
    pub fn plot(size: Size) -> Rect {
        let side = size.w.min(size.h).floor();
        Rect::new(
            ((size.w - side) / 2.0).floor(),
            ((size.h - side) / 2.0).floor(),
            side,
            side,
        )
    }

    /// The curve the signal travels at `input`.
    pub fn curve_at(&self, input: f32) -> f32 {
        curve_at(&self.params, input)
    }

    /// The input peak the shading shows.
    pub fn peak(&self) -> f32 {
        self.peak
    }

    /// What the read-out says: the auto gain's correction and the oversampling's latency.
    pub fn readout(&self) -> &str {
        &self.readout
    }

    fn readout_for(params: &[f64], latency: u32) -> String {
        let mut text = String::new();
        if params[AUTO_GAIN] >= 0.5 {
            let db = 20.0 * auto_gain(params).max(1.0e-6).log10();
            text = format!("auto {}", db_label(f64::from(db)));
        }
        if latency > 0 {
            if !text.is_empty() {
                text.push_str("   ");
            }
            text.push_str(&format!(
                "{} - {latency} smp latency",
                FACTORS[stages(params)]
            ));
        }
        text
    }
}

impl Picture for CurveView {
    fn new(device: &EditorContext) -> Self {
        let params = crate::gate::values_of(device);
        let latency = device.meter(LATENCY_SLOT).max(0.0) as u32;
        Self {
            readout: Self::readout_for(&params, latency),
            params,
            peak: 0.0,
            latency,
            labels: None,
        }
    }

    fn refresh(&mut self, ctx: &mut WidgetCtx, device: &EditorContext) {
        let now = crate::gate::values_of(device);
        let latency = device.meter(LATENCY_SLOT).max(0.0) as u32;
        if now != self.params || latency != self.latency {
            (self.params, self.latency) = (now, latency);
            self.readout = Self::readout_for(&self.params, latency);
            ctx.request_layout();
            ctx.request_paint();
        }
        let peak = device.meter(PEAK_SLOT);
        if (peak - self.peak).abs() >= PEAK_STEP {
            self.peak = peak;
            ctx.request_paint();
        }
    }
}

impl Widget for CurveView {
    fn theme_changed(&mut self, ctx: &mut WidgetCtx) {
        ctx.request_layout();
    }

    fn layout(&mut self, ctx: &mut LayoutCtx, _: Size) {
        let pal = Palette::of(ctx.theme());
        self.labels = Some((
            bold_text_in(ctx, "IN", 9.0, pal.text_dim),
            bold_text_in(ctx, "OUT", 9.0, pal.text_dim),
            text_in(ctx, &self.readout, 9.5, pal.text_dim),
        ));
    }

    fn paint(&mut self, ctx: &mut PaintCtx) {
        let pal = Palette::of(ctx.theme());
        let area = Self::plot(ctx.size());
        // The plot's interior: 4 px in, as `ui::plot::interior`.
        let (left, right, top, bottom) = (
            area.x + 4.0,
            area.x + area.w - 4.0,
            area.y + 4.0,
            area.y + area.h - 4.0,
        );
        let x_for = |v: f32| left + (v + AXIS_MAX) / (2.0 * AXIS_MAX) * (right - left);
        let y_for = |v: f32| bottom - (v + AXIS_MAX) / (2.0 * AXIS_MAX) * (bottom - top);
        let value_at = |x: f32| -AXIS_MAX + (x - left) / (right - left) * 2.0 * AXIS_MAX;

        ctx.fill(area, pal.well);
        for v in [-1.0, -0.5, 0.0, 0.5, 1.0] {
            ctx.fill(
                Rect::new(x_for(v).round(), area.y, 1.0, area.h),
                pal.divider,
            );
            ctx.fill(
                Rect::new(area.x, y_for(v).round(), area.w, 1.0),
                pal.divider,
            );
        }
        // Unity: the distance from it to the curve is the shaping.
        ctx.polyline(
            &[
                Point::new(x_for(-AXIS_MAX), y_for(-AXIS_MAX)),
                Point::new(x_for(AXIS_MAX), y_for(AXIS_MAX)),
            ],
            1.0,
            pal.faint.with_alpha(128),
        );

        if self.peak >= QUIET_PEAK {
            let peak = self.peak.min(AXIS_MAX);
            let (x0, x1) = (x_for(-peak), x_for(peak));
            ctx.fill(
                Rect::new(x0.min(x1), area.y, (x1 - x0).abs(), area.h),
                pal.play.with_alpha(31),
            );
            for side in [-peak, peak] {
                let y = y_for(self.curve_at(side).clamp(-AXIS_MAX, AXIS_MAX));
                let x = x_for(side);
                ctx.rounded(Rect::new(x - 3.5, y - 3.5, 7.0, 7.0), 3.5, pal.play);
            }
        }

        ctx.push_clip(area, 0.0);
        let curve: Vec<Point> = (0..=area.w as usize)
            .map(|px| {
                let x = area.x + px as f32;
                Point::new(x, y_for(self.curve_at(value_at(x))))
            })
            .collect();
        ctx.polyline(&curve, 2.0, pal.accent);
        ctx.pop_clip();

        ctx.stroke(
            area,
            0.0,
            Border {
                width: 1.0,
                colour: pal.divider,
            },
        );
        if let Some((inp, out, readout)) = &self.labels {
            let right_edge = area.x + area.w - 4.0;
            ctx.text(
                inp,
                Point::new(right_edge - inp.width(), area.y + area.h - 13.0),
            );
            ctx.text(out, Point::new(area.x + 4.0, area.y + 3.0));
            if !self.readout.is_empty() {
                ctx.text(readout, Point::new(area.x + 6.0, area.y + area.h - 14.0));
            }
        }
    }
}
