//! Dimension's editor (C++ `DimensionView`): a correlation meter opening from the centre, MONO, out
//! to both edges, WIDE, red when the output goes out of phase; and the five knobs.

use zonus_device_sdk::EditorContext;
use zonus_device_ui::parts::{Palette, text_in};
use zonus_ui::{
    Border, Colour, LayoutCtx, PaintCtx, Point, Rect, Size, TextLayout, Widget, WidgetCtx,
};

use super::{BASS_MONO, CORRELATION_SLOT, MIX, RATE, SPACE, WIDTH};
use crate::editor_kit::{KitEditor, KnobItem, Layout, Picture, hertz_2, percent_of};

/// The danger colour where a theme has none (`theme::danger`).
const DANGER: Colour = Colour::rgb(0xE05A4F);

pub fn bass_label(v: f64) -> String {
    if v <= 20.5 {
        "off".into()
    } else {
        format!("{} Hz", v.round())
    }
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
        knob(WIDTH, "WIDTH", percent_of),
        knob(BASS_MONO, "BASS", bass_label),
        knob(SPACE, "SPACE", percent_of),
        knob(RATE, "RATE", hertz_2),
        knob(MIX, "MIX", percent_of),
    ],
    upper_knobs: &[],
    knob_inset: 4.0,
    margin: 10.0,
    meters: 1,
};

pub static EDITOR: KitEditor<CorrelationView> = KitEditor {
    layout: &LAYOUT,
    hook: None,
};

/// How far the meter opens for a correlation: 0 at mono (1), all the way at 0 and below.
pub fn opening(correlation: f32) -> f32 {
    (1.0 - correlation).clamp(0.0, 1.0)
}

pub struct CorrelationView {
    correlation: f32,
    labels: Option<(TextLayout, TextLayout)>,
}

impl CorrelationView {
    pub fn correlation(&self) -> f32 {
        self.correlation
    }
}

impl Picture for CorrelationView {
    fn new(_: &EditorContext) -> Self {
        Self {
            correlation: 1.0,
            labels: None,
        }
    }

    fn refresh(&mut self, ctx: &mut WidgetCtx, device: &EditorContext) {
        let c = device.meter(CORRELATION_SLOT);
        if c != self.correlation {
            self.correlation = c;
            ctx.request_paint();
        }
    }
}

impl Widget for CorrelationView {
    fn theme_changed(&mut self, ctx: &mut WidgetCtx) {
        ctx.request_layout();
    }

    fn layout(&mut self, ctx: &mut LayoutCtx, _: Size) {
        let pal = Palette::of(ctx.theme());
        self.labels = Some((
            text_in(ctx, "MONO", 10.0, pal.text_dim),
            text_in(ctx, "WIDE", 10.0, pal.text_dim),
        ));
    }

    fn paint(&mut self, ctx: &mut PaintCtx) {
        let pal = Palette::of(ctx.theme());
        let size = ctx.size();
        ctx.rounded(ctx.bounds(), 4.0, pal.well);
        ctx.stroke(
            ctx.bounds(),
            4.0,
            Border {
                width: 1.0,
                colour: pal.divider,
            },
        );
        // The meter's area: 10 px in at the sides, 12 at the top and bottom.
        let m = Rect::new(10.0, 12.0, size.w - 20.0, size.h - 24.0);
        let mid = m.x + m.w / 2.0;
        ctx.fill(Rect::new(mid.round(), m.y, 1.0, m.h), pal.text_dim);
        let half = opening(self.correlation) * m.w / 2.0;
        let colour = if self.correlation < -0.05 {
            DANGER
        } else {
            pal.accent
        };
        if half > 0.0 {
            ctx.fill(
                Rect::new(mid - half, m.y + 6.0, half * 2.0, m.h - 12.0),
                colour.with_alpha(191),
            );
        }
        if let Some((mono, wide)) = &self.labels {
            ctx.text(
                mono,
                Point::new((mid - mono.width() / 2.0).round(), m.y + m.h - 2.0),
            );
            ctx.text(wide, Point::new(m.x, m.y - wide.height()));
            ctx.text(
                wide,
                Point::new((m.x + m.w - wide.width()).round(), m.y - wide.height()),
            );
        }
    }
}
