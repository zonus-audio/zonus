//! Tremolo / Pan's editor (C++ `TremoloView`): the gain each channel follows over two cycles (one
//! cycle cannot show two channels taking turns), drawn by the shape the audio runs, a marker riding
//! the LFO's phase and a dot on each channel's gain now; above it the shape, SYNC with its note
//! value, and the rate it runs at (or "no host tempo"); below it four knobs. While synced the rate
//! knob is off and shows the period the note value gives, as C++ `parts::syncedReadout` does.

use zonus_device_sdk::EditorContext;
use zonus_device_ui::parts::{Palette, bold_text_in};
use zonus_fx::tremolo::Shape;
use zonus_ui::{
    Border, Combo, Knob, LayoutCtx, PaintCtx, Point, Rect, Size, TextLayout, Ui, Widget, WidgetCtx,
};

use super::{
    DEPTH, DIV, DIVISIONS, DMOD, GAIN_SLOT_L, GAIN_SLOT_R, HZ_SLOT, MODIFIERS, OUTPUT, PHASE_SLOT,
    RATE, SHAPE, SHAPES, STEREO, SYNC, TEMPO_KNOWN_SLOT, shape_of,
};
use crate::editor_kit::{
    KitApp, KitEditor, KnobItem, Layout, Picture, TopItem, hertz_2, percent_of,
};
use zonus_dsp::contract::mul_add as fma;

const CYCLES: f32 = 2.0;

/// Stereo phase named for its ends: no offset is a tremolo, half a cycle a pan.
pub fn stereo_label(v: f64) -> String {
    if v < 0.02 {
        "tremolo".into()
    } else if v > 0.98 {
        "pan".into()
    } else {
        format!("{}°", (v * 180.0).round())
    }
}

pub fn output_label(v: f64) -> String {
    format!("{}{v:.1} dB", if v > 0.0 { "+" } else { "" })
}

/// The period of a rate, as the synced rate knob shows it.
pub fn period_label(hz: f64) -> String {
    let ms = 1000.0 / hz.max(0.001);
    if ms >= 1000.0 {
        format!("{:.2} s", ms / 1000.0)
    } else {
        format!("{} ms", ms.round())
    }
}

static LAYOUT: Layout = Layout {
    size: (600, 260),
    top: &[
        TopItem::Combo {
            index: SHAPE,
            labels: &SHAPES,
            width: 100.0,
            tooltip: "Sine is the opto tremolo in an old amp; square is a chopper (with its edges \
                      ramped, or every one of them would click); a saw is a repeating swell or fall",
        },
        TopItem::Gap(6.0),
        TopItem::Switch {
            index: SYNC,
            label: "SYNC",
            width: 62.0,
            tooltip: "Take the rate from the host tempo and a note value instead of the knob",
        },
        TopItem::Gap(6.0),
        TopItem::Combo {
            index: DIV,
            labels: &DIVISIONS,
            width: 66.0,
            tooltip: "The note value the rate follows while synced",
        },
        TopItem::Gap(4.0),
        TopItem::Combo {
            index: DMOD,
            labels: &MODIFIERS,
            width: 84.0,
            tooltip: "Dotted is one and a half of the note value; a triplet is two thirds of it",
        },
        TopItem::Readout,
    ],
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
            index: STEREO,
            caption: "STEREO",
            format: stereo_label,
            bipolar: false,
        },
        KnobItem {
            index: OUTPUT,
            caption: "OUTPUT",
            format: output_label,
            bipolar: true,
        },
    ],
    upper_knobs: &[],
    knob_inset: 4.0,
    margin: 10.0,
    meters: 5,
};

pub static EDITOR: KitEditor<GainView> = KitEditor {
    layout: &LAYOUT,
    hook: Some(after_update),
};

/// What is enabled and what the rate says, from the sync switch and the rate the device runs at.
fn after_update(app: &mut KitApp<GainView>, ui: &mut Ui) {
    let synced = app.context.value(SYNC) >= 0.5;
    let hz = f64::from(app.context.meter(HZ_SLOT));
    let lost = synced && app.context.meter(TEMPO_KNOWN_SLOT) < 0.5;
    for index in [DIV, DMOD] {
        if let Some(id) = app.combo_of(index) {
            ui.with_widget::<Combo, _>(id, |c, ctx| c.set_enabled(ctx, synced));
        }
    }
    if let Some(id) = app.knob_of(RATE) {
        let want = if synced {
            period_label(hz)
        } else {
            hertz_2(app.context.value(RATE))
        };
        ui.with_widget::<Knob, _>(id, |k, ctx| {
            k.set_enabled(ctx, !synced);
            if k.shown() != want {
                if synced {
                    k.set_format(ctx, move |_| period_label(hz));
                } else {
                    k.set_format(ctx, hertz_2);
                }
            }
        });
    }
    let text = if lost {
        "no host tempo".to_owned()
    } else {
        format!("{hz:.2} Hz")
    };
    app.set_readout(ui, &text, lost);
}

/// The gain over two cycles, both channels, the phase marker and the gains now.
pub struct GainView {
    shape: Shape,
    depth: f32,
    stereo: f32,
    phase: f32,
    gains: [f32; 2],
    title: Option<TextLayout>,
}

impl GainView {
    pub fn phase(&self) -> f32 {
        self.phase
    }

    pub fn gains(&self) -> [f32; 2] {
        self.gains
    }

    pub fn shape(&self) -> Shape {
        self.shape
    }

    /// The gain channel `ch` follows across `width` pixels, by the audio's own shape.
    pub fn trace(shape: Shape, depth: f32, stereo: f32, ch: usize, width: f32) -> Vec<f32> {
        let w = width.max(1.0);
        let off = if ch == 1 { 0.5 * stereo } else { 0.0 };
        (0..=width.max(0.0) as usize)
            .map(|px| {
                let phase = px as f32 / w * CYCLES + off;
                fma(-depth, 1.0 - shape.at(phase), 1.0)
            })
            .collect()
    }
}

impl Picture for GainView {
    fn new(device: &EditorContext) -> Self {
        Self {
            shape: shape_of(device.value(SHAPE)),
            depth: device.value(DEPTH) as f32,
            stereo: device.value(STEREO) as f32,
            phase: 0.0,
            gains: [1.0; 2],
            title: None,
        }
    }

    fn refresh(&mut self, ctx: &mut WidgetCtx, device: &EditorContext) {
        let shape = shape_of(device.value(SHAPE));
        let (depth, stereo) = (device.value(DEPTH) as f32, device.value(STEREO) as f32);
        if (shape, depth, stereo) != (self.shape, self.depth, self.stereo) {
            (self.shape, self.depth, self.stereo) = (shape, depth, stereo);
            ctx.request_paint();
        }
        let phase = device.meter(PHASE_SLOT);
        if (phase - self.phase).abs() > 0.002 {
            self.phase = phase;
            ctx.request_paint();
        }
        let gains = [device.meter(GAIN_SLOT_L), device.meter(GAIN_SLOT_R)];
        if gains != self.gains {
            self.gains = gains;
            ctx.request_paint();
        }
    }
}

impl Widget for GainView {
    fn theme_changed(&mut self, ctx: &mut WidgetCtx) {
        ctx.request_layout();
    }

    fn layout(&mut self, ctx: &mut LayoutCtx, _: Size) {
        let pal = Palette::of(ctx.theme());
        self.title = Some(bold_text_in(ctx, "L / R", 10.0, pal.text_dim));
    }

    fn paint(&mut self, ctx: &mut PaintCtx) {
        let pal = Palette::of(ctx.theme());
        let size = ctx.size();
        ctx.fill(ctx.bounds(), pal.well);
        let (top, bot) = (4.0, size.h - 4.0);
        let y_for = |g: f32| bot - g.clamp(0.0, 1.0) * (bot - top);
        ctx.fill(Rect::new(0.0, y_for(1.0).round(), size.w, 1.0), pal.divider);
        ctx.fill(Rect::new(0.0, y_for(0.0).round(), size.w, 1.0), pal.divider);
        for c in 1..CYCLES as usize {
            let x = (size.w * c as f32 / CYCLES).round();
            ctx.fill(Rect::new(x, top, 1.0, bot - top), pal.divider);
        }
        for (ch, (colour, width)) in [
            (pal.accent.with_alpha(242), 1.9),
            (pal.play.with_alpha(204), 1.5),
        ]
        .into_iter()
        .enumerate()
        {
            let pts: Vec<Point> = Self::trace(self.shape, self.depth, self.stereo, ch, size.w)
                .iter()
                .enumerate()
                .map(|(px, g)| Point::new(px as f32, y_for(*g)))
                .collect();
            ctx.polyline(&pts, width, colour);
        }
        let x = (self.phase / CYCLES * size.w).round();
        ctx.fill(
            Rect::new(x, top, 1.0, bot - top),
            pal.marker.with_alpha(217),
        );
        for (ch, colour) in [pal.accent, pal.play].into_iter().enumerate() {
            let y = y_for(self.gains[ch]);
            ctx.rounded(Rect::new(x - 3.5, y - 3.5, 7.0, 7.0), 3.5, colour);
        }
        ctx.stroke(
            ctx.bounds(),
            0.0,
            Border {
                width: 1.0,
                colour: pal.divider,
            },
        );
        if let Some(t) = &self.title {
            ctx.text(t, Point::new(6.0, 3.0));
        }
    }
}
