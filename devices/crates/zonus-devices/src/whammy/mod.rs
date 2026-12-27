//! The whammy (C++ `WhammyDevice`): one voice whose pitch the PEDAL sweeps through the range its
//! MODE gives. Heel is home in every up- and down-mode (the note as written, the toe the full
//! interval); the whammy mode is an octave down at the heel, in tune at the centre, an octave up at
//! the toe. The pedal is read every block and set on the shifter directly, which is what makes a
//! swept pitch rather than a stepped one. Dry and wet are aligned as in the detune (`detune`).
//!
//! Class B: the engine is `zonus-stretch`, as the
//! detune's.

use zonus_device_sdk::{Block, DeviceDef, ParamSpec, Processor};
use zonus_dsp::contract::mul_add as fma;

use crate::db::db_to_gain;
use crate::knob_panel::{KnobPanel, KnobSpec};
use crate::shifters::{Voices, dry_coeff, quality_for, quality_param};

pub const PEDAL: usize = 0;
pub const MODE: usize = 1;
pub const MIX: usize = 2;
pub const QUALITY: usize = 3;
pub const OUTPUT: usize = 4;
pub const DRYMUTE: usize = 5;

/// The classic settings; a preset stores the index, so the list is append-only.
pub static MODE_LABELS: [&str; 5] = [
    "Up 1 Oct",
    "Up 2 Oct",
    "Down 1 Oct",
    "Down 2 Oct",
    "Whammy +/-1 Oct",
];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    Up1Oct = 0,
    Up2Oct,
    Down1Oct,
    Down2Oct,
    Whammy,
}

impl Mode {
    /// The mode a parameter value names: `(Mode) (int) jlimit (0, 4, value)`.
    pub fn from_value(v: f64) -> Mode {
        match (v as f32).clamp(0.0, 4.0) as i32 {
            0 => Mode::Up1Oct,
            1 => Mode::Up2Oct,
            2 => Mode::Down1Oct,
            3 => Mode::Down2Oct,
            _ => Mode::Whammy,
        }
    }
}

/// Semitones for a pedal position, 0 (heel) to 1 (toe); outside the travel it is clamped.
pub fn semitones_for(mode: Mode, pedal: f32) -> f32 {
    let p = pedal.clamp(0.0, 1.0);
    match mode {
        Mode::Up1Oct => 12.0 * p,
        Mode::Up2Oct => 24.0 * p,
        Mode::Down1Oct => -12.0 * p,
        Mode::Down2Oct => -24.0 * p,
        // `24.0f * p - 12.0f`, fused as the C++ is.
        Mode::Whammy => fma(24.0, p, -12.0),
    }
}

static PARAMS: [ParamSpec; 6] = [
    // 0 heel, 1 toe: the control meant to be moved rather than set.
    ParamSpec::float("pedal", "Pedal", 0.0, 1.0, 0.0).with_step(0.001),
    ParamSpec::choice("mode", "Mode", &MODE_LABELS, 0),
    // Fully wet: in its whammy settings the shifted note replaces the played one.
    ParamSpec::float("mix", "Mix", 0.0, 1.0, 1.0).with_step(0.001),
    // Low: a pedal is played.
    quality_param(0),
    ParamSpec::float("output", "Output", -24.0, 12.0, 0.0)
        .with_step(0.1)
        .with_unit("dB"),
    ParamSpec::bool("drymute", "Mute Dry", false),
];

fn percent(v: f64) -> String {
    format!("{}%", (v * 100.0).round() as i64)
}

fn mode_short(v: f64) -> String {
    const NAMES: [&str; 5] = ["Up 1", "Up 2", "Dn 1", "Dn 2", "+/-1"];
    NAMES[(v.round() as i64).clamp(0, 4) as usize].to_string()
}

fn db(v: f64) -> String {
    format!("{v:.1} dB")
}

const fn knob(
    key: &'static str,
    caption: &'static str,
    format: fn(f64) -> String,
    bipolar: bool,
) -> KnobSpec {
    KnobSpec {
        key,
        caption,
        format: Some(format),
        parse: None,
        bipolar,
        choice: false,
        enabled_when: None,
    }
}

/// The C++ `KnobPanelView` the device makes: MODE and QUALITY on knobs, as there.
static EDITOR: KnobPanel = KnobPanel {
    knobs: &[
        knob("pedal", "Pedal", percent, false),
        knob("mode", "Mode", mode_short, false),
        knob("mix", "Mix", percent, false),
        knob("quality", "Quality", crate::detune::latency_label, false),
        knob("output", "Output", db, true),
    ],
};

/// The panel as its own type, for a test that builds it without a window.
pub fn editor() -> &'static KnobPanel {
    &EDITOR
}

pub static DEF: DeviceDef = DeviceDef {
    id: "whammy",
    name: "Whammy",
    category: "Pitch",
    features: &["audio-effect", "pitch-shifter", "stereo"],
    params: &PARAMS,
    presets: Some(include_str!("../../../../resources/presets/whammy.json")),
    create: || Box::new(Whammy::default()),
    editor: Some(&EDITOR),
    ..DeviceDef::DEFAULTS
};

/// What the pedal means now, in semitones.
pub fn pedal_semitones(p: &[f64]) -> f32 {
    semitones_for(Mode::from_value(p[MODE]), p[PEDAL] as f32)
}

pub struct Whammy {
    voices: Voices,
    /// The semitones on the voice; far off when the voice in use has to be given them.
    last: f32,
}

impl Default for Whammy {
    fn default() -> Self {
        Self {
            voices: Voices::default(),
            last: 1.0e9,
        }
    }
}

impl Processor for Whammy {
    fn activate(&mut self, sample_rate: f64, max_frames: u32) {
        let sr = if sample_rate > 0.0 {
            sample_rate
        } else {
            48_000.0
        };
        self.voices
            .activate(sr, max_frames, 1, quality_for(PARAMS[QUALITY].default));
        self.last = 1.0e9;
    }

    fn prime(&mut self, p: &[f64]) {
        self.voices.bank.select(quality_for(p[QUALITY]));
        self.last = 1.0e9;
    }

    fn latency(&self) -> u32 {
        self.voices.latency()
    }

    fn process(&mut self, block: &mut Block, p: &[f64]) {
        let chans = block.channels().min(2);
        let n = block.frames();
        if chans == 0 || n == 0 || !self.voices.fits(n) {
            return;
        }
        // QUALITY moved: the voice built for it, given the pedal again.
        if self.voices.bank.select(quality_for(p[QUALITY])) {
            self.last = 1.0e9;
        }

        let st = pedal_semitones(p);
        if (st - self.last).abs() > 1.0e-4 {
            self.voices.bank.voice(0).set_semitones(st);
            self.last = st;
        }

        self.voices.take_input(block, chans, n);
        self.voices.shift(0, n);
        self.voices.delay_dry(chans, n);

        let m = (p[MIX] as f32).clamp(0.0, 1.0);
        let dry = dry_coeff(m, p[DRYMUTE]);
        let out = db_to_gain(p[OUTPUT] as f32);
        let v = &self.voices;
        for c in 0..chans {
            let o = block.channel_mut(c);
            for i in 0..n {
                o[i] = fma(v.dry[c][i], dry, v.wet[0][i] * m) * out;
            }
        }
    }
}
