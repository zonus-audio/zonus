//! The arpeggiator's editor (C++ `ArpView`): the figure it is about to play, drawn as the notes it
//! is made of, over the lists (style, rate, its modifier, retrigger, transpose), HOLD and two rows
//! of knobs. Every control moves the same figure, so the picture is the read-out: it draws the
//! functions the device plays (`build_full_pattern` for the pitches, `step_start_in_beats` for
//! where each sits, so swing is visibly late, `velocity_at` for the shading, the gate for the
//! width), from the chord held now, or C major when nothing is.
//!
//! Two differences from the C++ view. It draws the scale's root: the C++ view leaves it at C whatever
//! ROOT says, so a Major or Minor transposition off C was drawn in the wrong key; this one draws what
//! is played. And it has controls for the two parameters the C++ view never showed (the person's
//! word, 2026-11-17): ROOT as a list after TRANSPOSE, RETRIG BEATS as the first knob of the lower
//! row; each greyed while it does not apply (ROOT outside Major and Minor, BEATS outside retrigger
//! Beat).

use zonus_arp::pattern::{Pattern, Scratch, build_full_pattern, step_start_in_beats, velocity_at};
use zonus_device_sdk::EditorContext;
use zonus_device_ui::parts::{Palette, text_in};
use zonus_ui::{Colour, LayoutCtx, PaintCtx, Point, Rect, Size, TextLayout, Widget, WidgetCtx};

use super::{
    DIVISIONS, DMOD, GATE, HELD_COUNT_SLOT, HELD_SLOTS, HOLD, MODIFIERS, OCTAVES, OFFSET, REPEATS,
    RETRIG, RETRIG_BEATS, RETRIGGERS, ROOTS, STYLE, SWING, TRANS_DIST, TRANS_MODE, TRANS_ROOT,
    TRANS_STEPS, TRANSPOSE_MODES, VEL_DECAY, VEL_TARGET, shape,
};
use crate::editor_kit::{KitApp, KitEditor, KnobItem, Layout, Picture, TopItem};

/// Past this many steps the bars stop being told apart: a longer figure is drawn to the edge and
/// said so.
const MAX_DRAWN_STEPS: usize = 32;

/// What the picture draws with nothing held: the chord everyone reads without thinking.
pub const REFERENCE_CHORD: [i32; 3] = [60, 64, 67];

fn whole(v: f64) -> String {
    format!("{}", v.round() as i64)
}

fn percent(v: f64) -> String {
    format!("{}%", (v as f32 * 100.0).round() as i64)
}

fn repeats(v: f64) -> String {
    let r = v.round() as i64;
    if r <= 0 {
        "\u{221E}".into()
    } else {
        r.to_string()
    }
}

fn decay(v: f64) -> String {
    if v as f32 <= 0.0005 {
        "off".into()
    } else {
        percent(v)
    }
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
    size: (660, 430),
    top: &[],
    controls: &[
        TopItem::Combo {
            index: STYLE,
            labels: &zonus_arp::pattern::STYLES,
            width: 144.0,
            tooltip: "How the held chord becomes a sequence.\n\nUp-Down turns around without \
                      replaying its turning points; Up & Down replays them. Converge walks \
                      outside-in, Diverge inside-out. Pinky and Thumb park the top or the bottom \
                      note between every step.",
        },
        TopItem::Gap(8.0),
        TopItem::Combo {
            index: super::DIV,
            labels: &DIVISIONS,
            width: 72.0,
            tooltip: "",
        },
        TopItem::Gap(8.0),
        TopItem::Combo {
            index: DMOD,
            labels: &MODIFIERS,
            width: 90.0,
            tooltip: "",
        },
        TopItem::Gap(8.0),
        TopItem::Combo {
            index: RETRIG,
            labels: &RETRIGGERS,
            width: 76.0,
            tooltip: "Where the pattern counts from. Off is absolute musical time, so the figure \
                      is where it would be had it been running all along; Note restarts it under \
                      your hand; Beat restarts it on a boundary.",
        },
        TopItem::Gap(8.0),
        TopItem::Combo {
            index: TRANS_MODE,
            labels: &TRANSPOSE_MODES,
            width: 80.0,
            tooltip: "Repeats the whole figure at a distance, STEPS times. Shift moves by \
                      semitones; the scale modes move by DEGREES, so the copy stays in the key \
                      rather than merely being higher.",
        },
        TopItem::Gap(8.0),
        TopItem::Combo {
            index: TRANS_ROOT,
            labels: &ROOTS,
            width: 58.0,
            tooltip: "The tonic of the scale Major and Minor transpose in. Said rather than \
                      guessed from the chord: an inversion's lowest note is not its root.",
        },
        TopItem::Gap(8.0),
        TopItem::Switch {
            index: HOLD,
            label: "HOLD",
            width: 70.0,
            tooltip: "A latch, not a sustain: let the keys go and it keeps playing, and the NEXT \
                      key you press starts a new chord rather than joining this one.",
        },
    ],
    controls_right: false,
    // The pattern's own controls above, what happens to it below.
    upper_knobs: &[&[
        knob(OCTAVES, "OCTAVES", whole, false),
        knob(OFFSET, "OFFSET", whole, false),
        knob(GATE, "GATE", percent, false),
        // Swing reads as its position, 50% straight; bipolar about it.
        knob(SWING, "SWING", percent, true),
        knob(REPEATS, "REPEATS", repeats, false),
    ]],
    knobs: &[
        knob(RETRIG_BEATS, "BEATS", whole, false),
        knob(TRANS_DIST, "DIST", whole, true),
        knob(TRANS_STEPS, "STEPS", whole, false),
        knob(VEL_DECAY, "VEL DECAY", decay, false),
        knob(VEL_TARGET, "VEL TO", whole, false),
    ],
    knob_inset: 2.0,
    margin: 10.0,
    meters: 1 + HELD_SLOTS,
};

pub static EDITOR: KitEditor<ArpPicture> = KitEditor {
    layout: &LAYOUT,
    hook: Some(after_update),
};

/// ROOT only for a scale transposition, RETRIG BEATS only for retrigger Beat; greyed otherwise.
fn after_update(app: &mut KitApp<ArpPicture>, ui: &mut zonus_ui::Ui) {
    let mode = app.context.value(TRANS_MODE).round() as i32;
    let in_scale = mode == 2 || mode == 3;
    let on_beat = app.context.value(RETRIG).round() as i32 == 2;
    if let Some(id) = app.combo_of(TRANS_ROOT) {
        ui.with_widget::<zonus_ui::Combo, _>(id, |c, ctx| c.set_enabled(ctx, in_scale));
    }
    if let Some(id) = app.knob_of(RETRIG_BEATS) {
        ui.with_widget::<zonus_ui::Knob, _>(id, |k, ctx| k.set_enabled(ctx, on_beat));
    }
}

/// The chord the device holds now, from its metering slots; the reference chord when none.
pub fn chord_from(device: &EditorContext) -> Vec<i32> {
    let n = (device.meter(HELD_COUNT_SLOT).max(0.0) as usize).min(HELD_SLOTS);
    if n == 0 {
        return REFERENCE_CHORD.to_vec();
    }
    (0..n).map(|k| device.meter(1 + k) as i32).collect()
}

/// A note's name with its octave, middle C as C3.
pub fn note_name(n: i32) -> String {
    const NAMES: [&str; 12] = [
        "C", "C#", "D", "D#", "E", "F", "F#", "G", "G#", "A", "A#", "B",
    ];
    format!(
        "{}{}",
        NAMES[n.rem_euclid(12) as usize],
        n.div_euclid(12) - 2
    )
}

/// `c` with its brightness scaled by `k` (each channel scaled alike).
fn brightness(c: Colour, k: f32) -> Colour {
    let ch = |v: u8| ((f32::from(v) * k).round().clamp(0.0, 255.0)) as u32;
    Colour::rgba(ch(c.r()) << 24 | ch(c.g()) << 16 | ch(c.b()) << 8 | u32::from(c.alpha()))
}

pub struct ArpPicture {
    chord: Vec<i32>,
    pattern: Vec<Vec<i32>>,
    swing: f32,
    gate: f32,
    vel_target: i32,
    vel_decay: f32,
    caption: Option<TextLayout>,
}

impl ArpPicture {
    /// The figure drawn now, every step of it (the picture shows the first 32).
    pub fn pattern(&self) -> &[Vec<i32>] {
        &self.pattern
    }

    /// The chord it was drawn from.
    pub fn chord(&self) -> &[i32] {
        &self.chord
    }

    /// The caption: the cycle's length, whether all of it is shown, and the range it covers.
    pub fn caption_text(&self) -> String {
        let Some((lo, hi)) = self.range() else {
            return String::new();
        };
        let drawn = self.pattern.len().min(MAX_DRAWN_STEPS);
        let mut s = format!("{} steps", self.pattern.len());
        if drawn < self.pattern.len() {
            s.push_str(&format!("  (first {drawn} shown)"));
        }
        s.push_str(&format!("   {} \u{2013} {}", note_name(lo), note_name(hi)));
        s
    }

    /// The pitches the drawn steps cover, at least an octave: a one-note figure is not one
    /// full-height slab.
    fn range(&self) -> Option<(i32, i32)> {
        let drawn = &self.pattern[..self.pattern.len().min(MAX_DRAWN_STEPS)];
        let lo = drawn.iter().flatten().copied().min()?;
        let hi = drawn.iter().flatten().copied().max()?;
        Some(if hi - lo < 11 {
            let pad = (11 - (hi - lo)) / 2 + 1;
            (lo - pad, hi + pad)
        } else {
            (lo, hi)
        })
    }
}

impl Picture for ArpPicture {
    fn new(device: &EditorContext) -> Self {
        let mut p = Self {
            chord: Vec::new(),
            pattern: Vec::new(),
            swing: 0.5,
            gate: 0.5,
            vel_target: 40,
            vel_decay: 0.0,
            caption: None,
        };
        p.read(device);
        p
    }

    fn refresh(&mut self, ctx: &mut WidgetCtx, device: &EditorContext) {
        self.read(device);
        ctx.request_layout();
        ctx.request_paint();
    }
}

impl ArpPicture {
    fn read(&mut self, device: &EditorContext) {
        let params: Vec<f64> = (0..device.params().len())
            .map(|i| device.value(i))
            .collect();
        self.chord = chord_from(device);
        let mut pattern = Pattern::with_room(self.chord.len());
        let mut scratch = Scratch::with_room(self.chord.len());
        build_full_pattern(&self.chord, &shape(&params), &mut pattern, &mut scratch);
        self.pattern = (0..pattern.len())
            .map(|i| pattern.step(i).to_vec())
            .collect();
        self.swing = params[SWING] as f32;
        self.gate = params[GATE] as f32;
        self.vel_target = params[VEL_TARGET].round() as i32;
        self.vel_decay = params[VEL_DECAY] as f32;
    }
}

impl Widget for ArpPicture {
    fn theme_changed(&mut self, ctx: &mut WidgetCtx) {
        ctx.request_layout();
    }

    fn layout(&mut self, ctx: &mut LayoutCtx, _: Size) {
        let pal = Palette::of(ctx.theme());
        let text = if self.pattern.is_empty() {
            "hold a chord".to_string()
        } else {
            self.caption_text()
        };
        self.caption = Some(text_in(ctx, &text, 12.0, pal.text_dim));
    }

    fn paint(&mut self, ctx: &mut PaintCtx) {
        let pal = Palette::of(ctx.theme());
        let size = ctx.size();
        let area = Rect::new(0.0, 0.0, size.w, size.h);
        ctx.fill(area, pal.panel);
        let Some((lo, hi)) = self.range() else {
            if let Some(t) = &self.caption {
                ctx.text(
                    t,
                    Point::new((size.w - t.width()) / 2.0, (size.h - t.height()) / 2.0),
                );
            }
            return;
        };
        let drawn = self.pattern.len().min(MAX_DRAWN_STEPS);
        let span = (hi - lo).max(1) as f32;
        let plot = Rect::new(10.0, 8.0, size.w - 20.0, size.h - 16.0);
        let row_h = (plot.h / (span + 1.0)).max(3.0);
        // Time from the scheduler's own function: a step is 1, swung.
        let total = step_start_in_beats(drawn as i64, 1.0, self.swing).max(1.0e-6);
        // The grid: a faint line per step, so a swung figure visibly sits off it.
        for i in 0..=drawn {
            let x = (plot.x + plot.w * (i as f32 / drawn as f32)).floor();
            ctx.fill(Rect::new(x, plot.y, 1.0, plot.h), pal.divider);
        }
        for (i, step) in self.pattern[..drawn].iter().enumerate() {
            let start = step_start_in_beats(i as i64, 1.0, self.swing);
            let end = step_start_in_beats(i as i64 + 1, 1.0, self.swing);
            let len = ((end - start) * f64::from(self.gate)).max(1.0e-6);
            let x = plot.x + plot.w * (start / total) as f32;
            let w = (plot.w * (len / total) as f32 - 1.0).max(2.0);
            // The drawing has no keys, so it shows the fade, not the touch. Velocity is colour.
            let vel = velocity_at(100, self.vel_target, self.vel_decay, i, drawn);
            let colour = brightness(pal.accent, 0.55 + 0.45 * vel as f32 / 127.0);
            for &n in step {
                let y = plot.y + plot.h - ((n - lo) as f32 / span) * (plot.h - row_h) - row_h;
                ctx.rounded(Rect::new(x + 1.0, y, w, row_h - 1.0), 2.0, colour);
            }
        }
        if let Some(t) = &self.caption {
            ctx.text(t, Point::new(size.w - 12.0 - t.width(), 6.0));
        }
        ctx.stroke(
            area,
            0.0,
            zonus_ui::Border {
                width: 1.0,
                colour: pal.divider,
            },
        );
    }
}
