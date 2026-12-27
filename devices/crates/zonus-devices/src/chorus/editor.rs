//! The chorus's and the flanger's editor (C++ `ModulationView`, one class for both): where each
//! channel's delay sits in its sweep right now, left and right, on a scale of the device's deepest
//! delay; and the knobs. The flanger has a feedback knob, the chorus none.

use zonus_device_sdk::EditorContext;
use zonus_device_ui::parts::{Palette, text_in};
use zonus_ui::{Border, LayoutCtx, PaintCtx, Point, Rect, Size, TextLayout, Widget, WidgetCtx};

use super::{CHORUS, DELAY_SLOT_L, DELAY_SLOT_R, FLANGER};
use crate::editor_kit::{KitEditor, KnobItem, Layout, Picture, hertz_2, percent_of};

const fn knob(index: usize, caption: &'static str, bipolar: bool) -> KnobItem {
    KnobItem {
        index,
        caption,
        format: percent_of,
        bipolar,
    }
}

const RATE: KnobItem = KnobItem {
    index: 0,
    caption: "RATE",
    format: hertz_2,
    bipolar: false,
};

static CHORUS_LAYOUT: Layout = Layout {
    size: (520, 186),
    top: &[],
    controls: &[],
    controls_right: false,
    knobs: &[
        RATE,
        knob(1, "DEPTH", false),
        knob(2, "MIX", false),
        knob(3, "WIDTH", false),
    ],
    upper_knobs: &[],
    knob_inset: 4.0,
    margin: 10.0,
    meters: 2,
};

static FLANGER_LAYOUT: Layout = Layout {
    size: (520, 186),
    top: &[],
    controls: &[],
    controls_right: false,
    knobs: &[
        RATE,
        knob(1, "DEPTH", false),
        knob(2, "FEEDBACK", true),
        knob(3, "MIX", false),
        knob(4, "WIDTH", false),
    ],
    upper_knobs: &[],
    knob_inset: 4.0,
    margin: 10.0,
    meters: 2,
};

pub static CHORUS_EDITOR: KitEditor<SweepView> = KitEditor {
    layout: &CHORUS_LAYOUT,
    hook: None,
};

pub static FLANGER_EDITOR: KitEditor<SweepView> = KitEditor {
    layout: &FLANGER_LAYOUT,
    hook: None,
};

/// Each channel's delay as a bar across a scale from 0 to the device's deepest delay.
pub struct SweepView {
    max_ms: f32,
    shown: [f32; 2],
    title: Option<TextLayout>,
    ends: Option<(TextLayout, TextLayout)>,
}

impl SweepView {
    pub fn shown(&self) -> [f32; 2] {
        self.shown
    }

    pub fn max_ms(&self) -> f32 {
        self.max_ms
    }
}

impl Picture for SweepView {
    fn new(device: &EditorContext) -> Self {
        let v = if device.device_id() == "flanger" {
            FLANGER
        } else {
            CHORUS
        };
        Self {
            max_ms: v.base_ms + v.sweep_ms,
            shown: [0.0; 2],
            title: None,
            ends: None,
        }
    }

    fn refresh(&mut self, ctx: &mut WidgetCtx, device: &EditorContext) {
        for (ch, slot) in [DELAY_SLOT_L, DELAY_SLOT_R].into_iter().enumerate() {
            let now = device.meter(slot);
            if (now - self.shown[ch]).abs() > 0.005 {
                self.shown[ch] = now;
                ctx.request_paint();
            }
        }
    }
}

impl Widget for SweepView {
    fn theme_changed(&mut self, ctx: &mut WidgetCtx) {
        ctx.request_layout();
    }

    fn layout(&mut self, ctx: &mut LayoutCtx, _: Size) {
        let pal = Palette::of(ctx.theme());
        self.title = Some(text_in(ctx, "delay sweep  (L / R)", 11.0, pal.text_dim));
        self.ends = Some((
            text_in(ctx, "0 ms", 10.0, pal.text_dim),
            text_in(ctx, &format!("{:.1} ms", self.max_ms), 10.0, pal.text_dim),
        ));
    }

    fn paint(&mut self, ctx: &mut PaintCtx) {
        let pal = Palette::of(ctx.theme());
        let size = ctx.size();
        let area = ctx.bounds();
        ctx.rounded(area, 4.0, pal.well);
        ctx.stroke(
            area,
            4.0,
            Border {
                width: 1.0,
                colour: pal.divider,
            },
        );
        let x_for = |ms: f32| 8.0 + (ms / self.max_ms.max(0.001)).clamp(0.0, 1.0) * (size.w - 16.0);
        for (ch, colour) in [pal.accent, pal.play].into_iter().enumerate() {
            let x = x_for(self.shown[ch]);
            ctx.fill(
                Rect::new(x - 2.0, 6.0, 4.0, size.h - 12.0),
                colour.with_alpha(230),
            );
        }
        if let Some(t) = &self.title {
            ctx.text(t, Point::new(8.0, 3.0));
        }
        if let Some((lo, hi)) = &self.ends {
            let y = size.h - lo.height() - 2.0;
            ctx.text(lo, Point::new(6.0, y));
            ctx.text(hi, Point::new((size.w - 6.0 - hi.width()).round(), y));
        }
    }
}
