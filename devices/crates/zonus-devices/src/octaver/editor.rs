//! The octaver's editor (C++ `OctaverView`): whether it is dividing, the note played and the two
//! below it (each lit while that octave sounds), or why nothing is divided; the input against the
//! gate; the seven knobs.

use zonus_device_sdk::EditorContext;
use zonus_device_ui::parts::{Palette, bold_text_in, text_in};
use zonus_ui::{
    Border, Colour, LayoutCtx, PaintCtx, Point, Rect, Size, TextLayout, Widget, WidgetCtx,
};

use super::{
    CLARITY_SLOT, DIRECT, DIVIDING_SLOT, GATE, HZ_SLOT, LEVEL_SLOT, OCT1, OCT2, OUTPUT, TONE,
    TRACK, gate_db,
};
use crate::compressor::editor::db_label;
use crate::compressor::gain_to_db;
use crate::editor_kit::{KitEditor, KnobItem, Layout, Picture};
use crate::pitch_tracker::note_name;

/// A frequency as the editor writes it.
pub fn hz_label(hz: f32) -> String {
    if hz >= 1000.0 {
        format!("{:.2} kHz", hz / 1000.0)
    } else {
        format!("{} Hz", hz.round())
    }
}

fn level_label(v: f64) -> String {
    if v <= -59.5 {
        "off".into()
    } else {
        db_label(v)
    }
}

/// The C++ writes "320 Hz  D#4 and below", which overruns the Rust knob's read-out; the same in
/// fewer characters.
fn tracking_label(v: f64) -> String {
    format!(
        "{} \u{2264}{}",
        hz_label(v as f32),
        note_name(v as f32, 440.0).0
    )
}

fn tone_label(v: f64) -> String {
    hz_label(v as f32)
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
    size: (660, 300),
    top: &[],
    controls: &[],
    controls_right: false,
    knobs: &[
        knob(DIRECT, "DIRECT", level_label, true),
        knob(OCT1, "OCT 1", level_label, true),
        knob(OCT2, "OCT 2", level_label, true),
        knob(TRACK, "TRACKING", tracking_label, false),
        knob(TONE, "TONE", tone_label, false),
        knob(GATE, "GATE", db_label, true),
        knob(OUTPUT, "OUTPUT", db_label, true),
    ],
    upper_knobs: &[],
    knob_inset: 3.0,
    margin: 10.0,
    meters: 4,
};

pub static EDITOR: KitEditor<StateView> = KitEditor {
    layout: &LAYOUT,
    hook: None,
};

/// What the divider is doing.
pub struct StateView {
    params: Vec<f64>,
    dividing: bool,
    level: f32,
    hz: f32,
    clarity: f32,
    title: Option<TextLayout>,
    notes: Vec<TextLayout>,
    captions: Vec<TextLayout>,
    message: Vec<TextLayout>,
    meter_caption: Option<TextLayout>,
}

impl StateView {
    /// Whether a note is heard clearly enough to name.
    pub fn heard(&self) -> bool {
        self.hz > 0.0 && self.clarity > 0.6
    }

    pub fn dividing(&self) -> bool {
        self.dividing
    }

    /// The three notes the editor names: played, an octave down, two down.
    pub fn named(&self) -> [String; 3] {
        [1.0, 0.5, 0.25].map(|k| note_name(self.hz * k, 440.0).0)
    }
}

impl Picture for StateView {
    fn new(device: &EditorContext) -> Self {
        Self {
            params: crate::gate::values_of(device),
            dividing: false,
            level: 0.0,
            hz: 0.0,
            clarity: 0.0,
            title: None,
            notes: Vec::new(),
            captions: Vec::new(),
            message: Vec::new(),
            meter_caption: None,
        }
    }

    fn refresh(&mut self, ctx: &mut WidgetCtx, device: &EditorContext) {
        let params = crate::gate::values_of(device);
        let dividing = device.meter(DIVIDING_SLOT) >= 0.5;
        let (hz, clarity) = (device.meter(HZ_SLOT), device.meter(CLARITY_SLOT));
        let level = device.meter(LEVEL_SLOT);
        // The meter falls a third of the way each update, rises at once.
        let shown = if level > self.level {
            level
        } else {
            self.level + (level - self.level) * 0.3
        };
        let texts_move = params != self.params
            || dividing != self.dividing
            || hz != self.hz
            || clarity != self.clarity
            || (shown < 0.001) != (self.level < 0.001);
        self.params = params;
        self.dividing = dividing;
        self.hz = hz;
        self.clarity = clarity;
        if (shown - self.level).abs() > 1.0e-6 {
            self.level = shown;
            ctx.request_paint();
        }
        if texts_move {
            ctx.request_layout();
            ctx.request_paint();
        }
    }

    fn busy(&self) -> bool {
        self.level > 1.0e-5
    }
}

impl Widget for StateView {
    fn theme_changed(&mut self, ctx: &mut WidgetCtx) {
        ctx.request_layout();
    }

    fn layout(&mut self, ctx: &mut LayoutCtx, _: Size) {
        let pal = Palette::of(ctx.theme());
        let play = Colour::rgb(0x32CD32);
        self.title = Some(bold_text_in(
            ctx,
            if self.dividing {
                "DIVIDING"
            } else {
                "NOT DIVIDING"
            },
            15.0,
            if self.dividing { play } else { pal.text_dim },
        ));
        self.notes.clear();
        self.captions.clear();
        self.message.clear();
        if self.heard() {
            let lit2 = self.dividing && self.params[OCT2] > -59.5;
            let colours = [
                pal.text,
                if self.dividing {
                    pal.accent
                } else {
                    pal.text_dim
                },
                if lit2 {
                    Colour::rgb(0xB4D2F0)
                } else {
                    pal.text_dim
                },
            ];
            for (k, c) in [1.0f32, 0.5, 0.25].iter().zip(colours) {
                let hz = self.hz * k;
                let text = format!("{}   {}", note_name(hz, 440.0).0, hz_label(hz));
                self.notes.push(bold_text_in(ctx, &text, 13.0, c));
            }
            for caption in ["PLAYED", "OCT 1", "OCT 2"] {
                self.captions
                    .push(bold_text_in(ctx, caption, 8.5, pal.text_dim));
            }
        } else if self.level < 0.001 {
            self.message
                .push(text_in(ctx, "Nothing playing.", 10.5, pal.text_dim));
        } else {
            for line in [
                "Playing, but no single note to divide: a chord, or above where TRACKING reaches.",
                "A divider is monophonic; that is the sound, not a fault.",
            ] {
                self.message.push(text_in(ctx, line, 10.5, pal.text_dim));
            }
        }
        self.meter_caption = Some(bold_text_in(ctx, "INPUT vs GATE", 8.0, pal.text_dim));
    }

    fn paint(&mut self, ctx: &mut PaintCtx) {
        let pal = Palette::of(ctx.theme());
        let size = ctx.size();
        let area = Rect::new(0.0, 0.0, size.w, size.h);
        ctx.fill(area, pal.well);
        let inner = Rect::new(16.0, 16.0, size.w - 32.0, size.h - 32.0);
        let mut y = inner.y;
        if let Some(t) = &self.title {
            ctx.text(
                t,
                Point::new((inner.x + (inner.w - t.width()) / 2.0).round(), y),
            );
        }
        y += 24.0;
        let third = inner.w / 3.0;
        for (k, t) in self.notes.iter().enumerate() {
            let cx = inner.x + third * (k as f32 + 0.5);
            ctx.text(t, Point::new((cx - t.width() / 2.0).round(), y));
        }
        for (k, t) in self.captions.iter().enumerate() {
            let cx = inner.x + third * (k as f32 + 0.5);
            ctx.text(t, Point::new((cx - t.width() / 2.0).round(), y + 19.0));
        }
        for (k, t) in self.message.iter().enumerate() {
            ctx.text(
                t,
                Point::new(
                    (inner.x + (inner.w - t.width()) / 2.0).round(),
                    y + k as f32 * 15.0,
                ),
            );
        }
        // The input against the gate, -80 to 0 dB across.
        let meter = Rect::new(inner.x, inner.y + inner.h - 12.0, inner.w, 12.0);
        ctx.fill(meter, pal.panel);
        let to_x = |db: f32| meter.x + ((db + 80.0) / 80.0).clamp(0.0, 1.0) * meter.w;
        let level_x = to_x(gain_to_db(self.level, -80.0));
        let fill = if self.dividing {
            Colour::rgb(0x32CD32)
        } else {
            pal.faint
        };
        ctx.fill(
            Rect::new(meter.x, meter.y, (level_x - meter.x).max(0.0), meter.h),
            fill,
        );
        let gx = to_x(gate_db(&self.params)).round();
        ctx.fill(Rect::new(gx, meter.y, 1.0, meter.h), Colour::rgb(0xC87832));
        if let Some(t) = &self.meter_caption {
            ctx.text(t, Point::new(meter.x, meter.y - 12.0));
        }
        ctx.stroke(
            area,
            0.0,
            Border {
                width: 1.0,
                colour: pal.divider,
            },
        );
    }
}
