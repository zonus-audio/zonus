//! The enhancer's editor (C++ `EnhancerView`): the spectrum from 20 Hz to 20 kHz with the low band
//! below LF FREQ and the high band above HF FREQ, each lit by how much it is adding now, a bar
//! rising with it; and the five knobs.

use zonus_device_sdk::EditorContext;
use zonus_device_ui::parts::{Palette, text_in};
use zonus_device_ui::spectrum::LogAxis;
use zonus_ui::{Border, LayoutCtx, PaintCtx, Point, Rect, Size, TextLayout, Widget, WidgetCtx};

use super::{HF_ACTIVITY_SLOT, HF_AMOUNT, HF_FREQ, LF_ACTIVITY_SLOT, LF_AMOUNT, LF_FREQ, MIX};
use crate::editor_kit::{KitEditor, KnobItem, Layout, Picture, percent_of};

const AXIS: LogAxis = LogAxis::new(20.0, 20_000.0);

pub fn hz_label(v: f64) -> String {
    if v >= 1000.0 {
        format!("{:.1} kHz", v / 1000.0)
    } else {
        format!("{} Hz", v.round())
    }
}

pub fn whole_hz(v: f64) -> String {
    format!("{} Hz", v.round())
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
    size: (520, 216),
    top: &[],
    controls: &[],
    controls_right: false,
    knobs: &[
        knob(HF_FREQ, "HF FREQ", hz_label),
        knob(HF_AMOUNT, "HF", percent_of),
        knob(LF_FREQ, "LF FREQ", whole_hz),
        knob(LF_AMOUNT, "LF", percent_of),
        knob(MIX, "MIX", percent_of),
    ],
    upper_knobs: &[],
    knob_inset: 4.0,
    margin: 10.0,
    meters: 2,
};

pub static EDITOR: KitEditor<BandView> = KitEditor {
    layout: &LAYOUT,
    hook: None,
};

/// The two bands and how much each adds.
pub struct BandView {
    lf_hz: f32,
    hf_hz: f32,
    lf_activity: f32,
    hf_activity: f32,
    labels: Option<(TextLayout, TextLayout)>,
}

impl BandView {
    /// (low band's edge, high band's edge, low activity, high activity).
    pub fn shown(&self) -> (f32, f32, f32, f32) {
        (self.lf_hz, self.hf_hz, self.lf_activity, self.hf_activity)
    }
}

impl Picture for BandView {
    fn new(device: &EditorContext) -> Self {
        Self {
            lf_hz: device.value(LF_FREQ) as f32,
            hf_hz: device.value(HF_FREQ) as f32,
            lf_activity: 0.0,
            hf_activity: 0.0,
            labels: None,
        }
    }

    fn refresh(&mut self, ctx: &mut WidgetCtx, device: &EditorContext) {
        let now = (
            device.value(LF_FREQ) as f32,
            device.value(HF_FREQ) as f32,
            device.meter(LF_ACTIVITY_SLOT),
            device.meter(HF_ACTIVITY_SLOT),
        );
        if now != self.shown() {
            (self.lf_hz, self.hf_hz, self.lf_activity, self.hf_activity) = now;
            ctx.request_paint();
        }
    }
}

impl Widget for BandView {
    fn theme_changed(&mut self, ctx: &mut WidgetCtx) {
        ctx.request_layout();
    }

    fn layout(&mut self, ctx: &mut LayoutCtx, _: Size) {
        let pal = Palette::of(ctx.theme());
        self.labels = Some((
            text_in(ctx, "LF", 10.0, pal.text_dim),
            text_in(ctx, "HF", 10.0, pal.text_dim),
        ));
    }

    fn paint(&mut self, ctx: &mut PaintCtx) {
        let pal = Palette::of(ctx.theme());
        let size = ctx.size();
        ctx.rounded(ctx.bounds(), 4.0, pal.well);
        let x_for = |hz: f32| AXIS.proportion(hz) * size.w;
        let (y0, y1) = (4.0, size.h - 4.0);
        let (lf_x, hf_x) = (x_for(self.lf_hz), x_for(self.hf_hz));
        let alpha = |a: f32| ((0.06 + 0.65 * a.clamp(0.0, 1.0)) * 255.0) as u8;
        let lf = Rect::new(0.0, y0, lf_x, y1 - y0);
        let hf = Rect::new(hf_x, y0, size.w - hf_x, y1 - y0);
        ctx.fill(lf, pal.play.with_alpha(alpha(self.lf_activity)));
        ctx.fill(hf, pal.accent.with_alpha(alpha(self.hf_activity)));
        for (r, level, colour) in [
            (lf, self.lf_activity, pal.play),
            (hf, self.hf_activity, pal.accent),
        ] {
            let h = (y1 - y0) * level.clamp(0.0, 1.0);
            if h > 0.0 && r.w > 4.0 {
                ctx.fill(
                    Rect::new(r.x + 2.0, y1 - h, r.w - 4.0, h),
                    colour.with_alpha(204),
                );
            }
        }
        for hz in [100.0, 1000.0, 10_000.0] {
            ctx.fill(Rect::new(x_for(hz).round(), y0, 1.0, y1 - y0), pal.divider);
        }
        ctx.stroke(
            ctx.bounds(),
            4.0,
            Border {
                width: 1.0,
                colour: pal.divider,
            },
        );
        if let Some((l, h)) = &self.labels {
            ctx.text(l, Point::new(4.0, y0));
            ctx.text(h, Point::new((size.w - 4.0 - h.width()).round(), y0));
        }
    }
}
