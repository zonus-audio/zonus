//! The phaser's editor (C++ `PhaserView`): where the notches are right now. Two allpass stages make
//! one notch, at `fc * tan((2k + 1) * pi / (2 * stages))` for a cascade of identical first-order
//! allpasses with corner `fc`, so the picture is the notches themselves, left and right, sweeping
//! on a log axis; then the stage list and six knobs.

use zonus_device_sdk::EditorContext;
use zonus_device_ui::parts::{Palette, text_in};
use zonus_device_ui::spectrum::LogAxis;
use zonus_ui::{Border, LayoutCtx, PaintCtx, Point, Rect, Size, TextLayout, Widget, WidgetCtx};

use super::{
    CENTRE, DEPTH, FEEDBACK, MIX, RATE, SPREAD, STAGES, SWEEP_SLOT_L, SWEEP_SLOT_R, stages_for,
};
use crate::editor_kit::{KitEditor, KnobItem, Layout, Picture, TopItem, hertz_2, percent_of};

const AXIS: LogAxis = LogAxis::new(100.0, 12_000.0);
const GRID_HZ: [f32; 6] = [200.0, 500.0, 1000.0, 2000.0, 5000.0, 10_000.0];
const LABEL_HZ: [f32; 3] = [200.0, 1000.0, 5000.0];

/// A frequency as the phaser's editor writes it.
pub fn hz_label(hz: f64) -> String {
    if hz >= 10_000.0 {
        format!("{} kHz", (hz / 1000.0).round())
    } else if hz >= 1000.0 {
        format!("{:.1} kHz", hz / 1000.0)
    } else {
        format!("{} Hz", hz.round())
    }
}

static LAYOUT: Layout = Layout {
    size: (620, 206),
    top: &[TopItem::Combo {
        index: STAGES,
        labels: &["4 stages", "6 stages", "8 stages", "12 stages"],
        width: 100.0,
        tooltip: "Two stages make one notch, so this is how many holes the sweep drags through the \
                  spectrum - and how thick the effect gets",
    }],
    controls: &[],
    controls_right: false,
    knobs: &[
        KnobItem {
            index: RATE,
            caption: "RATE",
            format: hertz_2,
            bipolar: false,
        },
        KnobItem {
            index: DEPTH,
            caption: "DEPTH",
            format: percent_of,
            bipolar: false,
        },
        KnobItem {
            index: CENTRE,
            caption: "CENTRE",
            format: hz_label,
            bipolar: false,
        },
        KnobItem {
            index: FEEDBACK,
            caption: "FEEDBACK",
            format: percent_of,
            bipolar: true,
        },
        KnobItem {
            index: MIX,
            caption: "DEPTH MIX",
            format: percent_of,
            bipolar: false,
        },
        KnobItem {
            index: SPREAD,
            caption: "WIDTH",
            format: percent_of,
            bipolar: false,
        },
    ],
    upper_knobs: &[],
    knob_inset: 3.0,
    margin: 10.0,
    meters: 2,
};

pub static EDITOR: KitEditor<NotchView> = KitEditor {
    layout: &LAYOUT,
    hook: None,
};

/// The notch frequencies of `stages` identical first-order allpasses with corner `fc`.
pub fn notches(fc: f32, stages: usize) -> Vec<f32> {
    let stages = stages.max(2);
    (0..stages / 2)
        .map(|k| fc * ((2 * k + 1) as f32 * std::f32::consts::PI / (2 * stages) as f32).tan())
        .collect()
}

/// The notches of both channels sweeping, on a log axis from 100 Hz to 12 kHz.
pub struct NotchView {
    shown: [f32; 2],
    stages: usize,
    title: String,
    title_layout: Option<TextLayout>,
    labels: Vec<TextLayout>,
}

impl NotchView {
    pub fn shown(&self) -> [f32; 2] {
        self.shown
    }

    pub fn title(&self) -> &str {
        &self.title
    }

    fn title_for(stages: usize) -> String {
        let n = stages.max(2) / 2;
        format!("{n} {}  (L / R)", if n == 1 { "notch" } else { "notches" })
    }
}

impl Picture for NotchView {
    fn new(device: &EditorContext) -> Self {
        let stages = stages_for(device.value(STAGES));
        Self {
            shown: [0.0; 2],
            stages,
            title: Self::title_for(stages),
            title_layout: None,
            labels: Vec::new(),
        }
    }

    fn refresh(&mut self, ctx: &mut WidgetCtx, device: &EditorContext) {
        for (ch, slot) in [SWEEP_SLOT_L, SWEEP_SLOT_R].into_iter().enumerate() {
            let now = device.meter(slot);
            if (now - self.shown[ch]).abs() > 0.5 {
                self.shown[ch] = now;
                ctx.request_paint();
            }
        }
        let stages = stages_for(device.value(STAGES));
        if stages != self.stages {
            self.stages = stages;
            self.title = Self::title_for(stages);
            ctx.request_layout();
            ctx.request_paint();
        }
    }
}

impl Widget for NotchView {
    fn theme_changed(&mut self, ctx: &mut WidgetCtx) {
        ctx.request_layout();
    }

    fn layout(&mut self, ctx: &mut LayoutCtx, _: Size) {
        let pal = Palette::of(ctx.theme());
        self.title_layout = Some(text_in(ctx, &self.title, 11.0, pal.text_dim));
        self.labels = LABEL_HZ
            .iter()
            .map(|hz| text_in(ctx, &hz_label(f64::from(*hz)), 10.0, pal.text_dim))
            .collect();
    }

    fn paint(&mut self, ctx: &mut PaintCtx) {
        let pal = Palette::of(ctx.theme());
        let size = ctx.size();
        let area = ctx.bounds();
        ctx.rounded(area, 4.0, pal.well);
        let x_for = |hz: f32| 6.0 + AXIS.proportion(hz) * (size.w - 12.0);
        for hz in GRID_HZ {
            ctx.fill(
                Rect::new(x_for(hz).round(), 4.0, 1.0, size.h - 18.0),
                pal.divider,
            );
        }
        for (ch, colour) in [pal.accent, pal.play].into_iter().enumerate() {
            for f in notches(self.shown[ch], self.stages) {
                if !(AXIS.lo..=AXIS.hi).contains(&f) {
                    continue;
                }
                ctx.fill(
                    Rect::new(x_for(f) - 1.5, 5.0, 3.0, size.h - 20.0),
                    colour.with_alpha(217),
                );
            }
        }
        ctx.stroke(
            area,
            4.0,
            Border {
                width: 1.0,
                colour: pal.divider,
            },
        );
        for (hz, t) in LABEL_HZ.iter().zip(&self.labels) {
            let x = (x_for(*hz) - t.width() / 2.0).round();
            ctx.text(t, Point::new(x, size.h - t.height() - 1.0));
        }
        if let Some(t) = &self.title_layout {
            ctx.text(t, Point::new(8.0, 3.0));
        }
    }
}
