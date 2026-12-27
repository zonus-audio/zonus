//! The bit crusher's editor (C++ `BitCrusherView`): a demonstration wave, two cycles of a sine
//! drawn clean and drawn crushed by the same staircase and hold the audio runs, over a window wide
//! enough to show a held sample as a step; above it the bits, the levels and the samples held; and
//! the knobs. The rate reads "off" while it is at or above the host's rate.

use zonus_device_sdk::EditorContext;
use zonus_device_ui::parts::{Palette, bold_text_in, text_in};
use zonus_fx::saturation::{bit_crush, hold_length};
use zonus_ui::{Border, Knob, LayoutCtx, PaintCtx, Point, Size, TextLayout, Ui, Widget, WidgetCtx};

use super::{BITS, MIX, OUTPUT, RATE};
use crate::editor_kit::{KitApp, KitEditor, KnobItem, Layout, Picture, percent_of};

const AMPLITUDE: f32 = 0.85;
/// Steps to aim for across one cycle when holding.
const STEPS_PER_CYCLE: f32 = 7.0;
/// Input samples at least, so a smooth wave still looks smooth.
const MIN_WINDOW: f32 = 96.0;

pub fn bits_label(v: f64) -> String {
    format!("{v:.1}")
}

pub fn db_label(v: f64) -> String {
    format!("{}{v:.1} dB", if v > 0.0 { "+" } else { "" })
}

/// The rate as the knob shows it at the host's `rate`: "off" when it reduces nothing.
pub fn rate_label(v: f64, host_rate: f64) -> String {
    if hold_length(v as f32, host_rate) <= 1.0 {
        "off".into()
    } else if v >= 1000.0 {
        format!("{:.1} kHz", v / 1000.0)
    } else {
        format!("{} Hz", v.round())
    }
}

static LAYOUT: Layout = Layout {
    size: (580, 286),
    top: &[],
    controls: &[],
    controls_right: false,
    knobs: &[
        KnobItem {
            index: BITS,
            caption: "BITS",
            format: bits_label,
            bipolar: false,
        },
        KnobItem {
            index: RATE,
            caption: "RATE",
            format: |v| rate_label(v, 0.0),
            bipolar: false,
        },
        KnobItem {
            index: MIX,
            caption: "MIX",
            format: percent_of,
            bipolar: false,
        },
        KnobItem {
            index: OUTPUT,
            caption: "OUTPUT",
            format: db_label,
            bipolar: true,
        },
    ],
    upper_knobs: &[],
    knob_inset: 2.0,
    margin: 8.0,
    meters: 0,
};

pub static EDITOR: KitEditor<WaveDemo> = KitEditor {
    layout: &LAYOUT,
    hook: Some(after_update),
};

/// The rate knob reads "off" at the host's rate, which only the running device knows.
fn after_update(app: &mut KitApp<WaveDemo>, ui: &mut Ui) {
    let host = app.context.sample_rate().unwrap_or(0.0);
    let want = rate_label(app.context.value(RATE), host);
    if let Some(id) = app.knob_of(RATE) {
        ui.with_widget::<Knob, _>(id, |k, ctx| {
            if k.shown() != want {
                k.set_format(ctx, move |v| rate_label(v, host));
            }
        });
    }
}

/// The demonstration wave, clean and crushed.
pub struct WaveDemo {
    bits: f32,
    hold: f32,
    caption: String,
    caption_layout: Option<TextLayout>,
    footer: Option<TextLayout>,
}

impl WaveDemo {
    fn window(&self) -> f32 {
        MIN_WINDOW.max(self.hold * STEPS_PER_CYCLE * 2.0)
    }

    fn wave(window: f32, sample: f32) -> f32 {
        AMPLITUDE * (2.0 * std::f32::consts::TAU * sample / window).sin()
    }

    /// The crushed wave, one value a sample across the window: what the audio makes of it.
    pub fn crushed(&self) -> Vec<f32> {
        let window = self.window();
        let (mut phase, mut held) = (1.0f32, 0.0f32);
        (0..=window.ceil() as usize)
            .map(|sample| {
                phase += 1.0 / self.hold;
                if phase >= 1.0 {
                    phase -= phase.floor();
                    held = bit_crush(Self::wave(window, sample as f32), self.bits);
                }
                held
            })
            .collect()
    }

    pub fn caption(&self) -> &str {
        &self.caption
    }

    fn caption_for(bits: f32, hold: f32) -> String {
        let levels = 2.0f32.powf(bits.clamp(1.0, 16.0)).round() as i64;
        let mut text = format!("{bits:.1} bits - {levels} levels");
        if hold > 1.0 {
            text += &format!("   holding {hold:.1} samples");
        }
        text
    }
}

impl Picture for WaveDemo {
    fn new(device: &EditorContext) -> Self {
        let mut w = Self {
            bits: 0.0,
            hold: 0.0,
            caption: String::new(),
            caption_layout: None,
            footer: None,
        };
        w.bits = device.value(BITS) as f32;
        w.hold = 1.0;
        w.caption = Self::caption_for(w.bits, w.hold);
        w
    }

    fn refresh(&mut self, ctx: &mut WidgetCtx, device: &EditorContext) {
        let bits = device.value(BITS) as f32;
        let hold = hold_length(
            device.value(RATE) as f32,
            device.sample_rate().unwrap_or(0.0),
        );
        if (bits, hold) != (self.bits, self.hold) {
            (self.bits, self.hold) = (bits, hold);
            self.caption = Self::caption_for(bits, hold);
            ctx.request_layout();
            ctx.request_paint();
        }
    }
}

impl Widget for WaveDemo {
    fn theme_changed(&mut self, ctx: &mut WidgetCtx) {
        ctx.request_layout();
    }

    fn layout(&mut self, ctx: &mut LayoutCtx, _: Size) {
        let pal = Palette::of(ctx.theme());
        self.caption_layout = Some(bold_text_in(ctx, &self.caption, 11.0, pal.text));
        self.footer = Some(text_in(ctx, "demonstration wave", 10.0, pal.text_dim));
    }

    fn paint(&mut self, ctx: &mut PaintCtx) {
        let pal = Palette::of(ctx.theme());
        let size = ctx.size();
        ctx.fill(ctx.bounds(), pal.well);
        // The plot's interior: 4 px in, as `ui::plot::interior`.
        let (left, right, top, bottom) = (4.0, size.w - 4.0, 4.0, size.h - 4.0);
        let window = self.window();
        let x_for = |sample: f32| left + sample / window * (right - left);
        let y_for = |v: f32| bottom - (v.clamp(-1.0, 1.0) + 1.0) / 2.0 * (bottom - top);
        ctx.fill(
            zonus_ui::Rect::new(0.0, y_for(0.0).round(), size.w, 1.0),
            pal.divider,
        );
        let clean: Vec<Point> = (0..=size.w as usize)
            .map(|px| {
                let sample = (px as f32 - left) / (right - left) * window;
                Point::new(px as f32, y_for(Self::wave(window, sample)))
            })
            .collect();
        ctx.polyline(&clean, 1.0, pal.faint.with_alpha(140));
        let mut steps = Vec::new();
        for (sample, v) in self.crushed().iter().enumerate() {
            let y = y_for(*v);
            steps.push(Point::new(x_for(sample as f32), y));
            steps.push(Point::new(x_for(sample as f32 + 1.0), y));
        }
        ctx.polyline(&steps, 1.6, pal.accent);
        ctx.stroke(
            ctx.bounds(),
            0.0,
            Border {
                width: 1.0,
                colour: pal.divider,
            },
        );
        if let Some(t) = &self.caption_layout {
            ctx.text(t, Point::new(6.0, 3.0));
        }
        if let Some(t) = &self.footer {
            ctx.text(t, Point::new(6.0, size.h - t.height() - 2.0));
        }
    }
}
