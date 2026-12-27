//! The tuner (C++ `TunerDevice`): pass-through, it does not change the audio. Single mode reads one
//! note through `pitch_tracker.rs` (McLeod's method, the phase refinement on); poly mode reads every
//! open string of the chosen tuning at once (`poly.rs`); Auto runs both and shows whichever fits
//! what is played (`auto_switch.rs`). The reference A is a parameter because it changes every
//! reading. Only the active mode's analysis runs, and a change of mode starts it clean.
//!
//! Class A in what it plays: nothing. What the editor reads
//! is held by the device's C++ tests, ported.

use zonus_device_sdk::{Block, DeviceDef, ParamSpec, Processor};

use crate::pitch_tracker::PitchTracker;

pub mod auto_switch;
pub mod editor;
pub mod poly;
pub mod tunings;

use auto_switch::AutoSwitch;
use poly::PolyTuner;
use tunings::MAX_STRINGS;

pub const REF_A: usize = 0;
pub const MODE: usize = 1;
pub const TUNING: usize = 2;
pub const CAPO: usize = 3;

pub const MODE_LABELS: [&str; 3] = ["Single", "Poly", "Auto"];

/// The metering slots: the single reading, what Auto shows, and each string's reading.
pub const HZ_SLOT: usize = 0;
pub const CLARITY_SLOT: usize = 1;
pub const SHOWS_POLY_SLOT: usize = 2;
pub const STRINGS_SLOT: usize = 3;
pub const STRING_BASE: usize = 4;
/// Per string: heard, hz, level, target, shared.
pub const STRING_SLOTS: usize = 5;
pub const SLOTS: usize = STRING_BASE + MAX_STRINGS * STRING_SLOTS;

static PARAMS: [ParamSpec; 4] = [
    ParamSpec::float("refA", "Reference A", 430.0, 450.0, 440.0)
        .with_step(0.5)
        .with_unit("Hz"),
    ParamSpec::choice("mode", "Mode", &MODE_LABELS, 0),
    ParamSpec::choice("tuning", "Tuning", &tunings::NAMES, 0),
    ParamSpec::int("capo", "Capo", 0, 12, 0),
];

pub static DEF: DeviceDef = DeviceDef {
    id: "tuner",
    name: "Tuner",
    category: "Metering",
    features: &["analyzer", "stereo"],
    params: &PARAMS,
    presets: Some(include_str!("../../../../resources/presets/tuner.json")),
    create: || Box::new(Tuner::default()),
    editor: Some(&editor::EDITOR),
    meter_slots: SLOTS,
    ..DeviceDef::DEFAULTS
};

/// The parameter's mode.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    Single,
    Poly,
    Auto,
}

impl Mode {
    pub fn of(p: &[f64]) -> Mode {
        match (p[MODE] as f32).round() as i32 {
            2 => Mode::Auto,
            1 => Mode::Poly,
            _ => Mode::Single,
        }
    }
}

pub fn reference_a(p: &[f64]) -> f32 {
    p[REF_A] as f32
}

/// The strings poly mode listens for: the tuning's, raised by the capo, against the reference A.
pub fn string_targets(p: &[f64]) -> ([f32; MAX_STRINGS], usize) {
    let t = tunings::at((p[TUNING] as f32).round() as i32);
    let capo = (p[CAPO] as f32).round() as i32;
    let a = reference_a(p);
    let mut hz = [0.0f32; MAX_STRINGS];
    for (s, h) in hz.iter_mut().enumerate().take(t.count) {
        *h = tunings::string_hz(t, s, capo, a);
    }
    (hz, t.count)
}

/// One string's reading as the device publishes it.
pub fn string_slot(s: usize, field: usize) -> usize {
    STRING_BASE + s * STRING_SLOTS + field
}

pub struct Tuner {
    tracker: PitchTracker,
    poly: PolyTuner,
    auto: AutoSwitch,
    mono: Vec<f32>,
    rate: f64,
    last_mode: Option<Mode>,
}

impl Default for Tuner {
    fn default() -> Self {
        let mut tracker = PitchTracker::default();
        // A tuner is the one place the last cent matters more than following a moving pitch.
        tracker.set_phase_refinement(true);
        Self {
            tracker,
            poly: PolyTuner::default(),
            auto: AutoSwitch::default(),
            mono: Vec::new(),
            rate: 48_000.0,
            last_mode: None,
        }
    }
}

impl Tuner {
    pub fn tracker(&self) -> &PitchTracker {
        &self.tracker
    }

    pub fn poly(&self) -> &PolyTuner {
        &self.poly
    }

    /// One block of the mono signal through the analyses `p`'s mode runs: what `process` does once
    /// the channels are summed, and what a test drives without a host.
    pub fn hear(&mut self, mono: &[f32], p: &[f64]) {
        let m = Mode::of(p);
        if self.last_mode != Some(m) {
            self.tracker.reset();
            self.poly.reset();
            self.auto.reset();
            self.last_mode = Some(m);
        }
        if m != Mode::Single {
            let (hz, count) = string_targets(p);
            self.poly.set_strings(&hz[..count]);
            self.poly.process(mono);
        }
        if m != Mode::Poly {
            self.tracker.process(mono);
        }
        if m == Mode::Auto {
            self.auto
                .update(self.poly.num_heard(), mono.len() as f64 / self.rate);
        }
    }

    /// What the editor shows: Single or Poly, Auto resolved.
    pub fn display_mode(&self, p: &[f64]) -> Mode {
        match Mode::of(p) {
            Mode::Auto if self.auto.shows_poly() => Mode::Poly,
            Mode::Auto => Mode::Single,
            m => m,
        }
    }
}

impl Processor for Tuner {
    fn activate(&mut self, sample_rate: f64, max_frames: u32) {
        self.rate = if sample_rate > 0.0 {
            sample_rate
        } else {
            48_000.0
        };
        self.tracker.prepare(sample_rate);
        self.poly.prepare(sample_rate);
        self.auto.reset();
        self.mono = vec![0.0; (max_frames as usize).max(1)];
        self.last_mode = None;
    }

    fn prime(&mut self, params: &[f64]) {
        let (hz, count) = string_targets(params);
        self.poly.set_strings(&hz[..count]);
        self.last_mode = Some(Mode::of(params));
    }

    fn process(&mut self, block: &mut Block, p: &[f64]) {
        let n = block.frames();
        let chans = block.channels();
        if chans == 0 || n == 0 || self.mono.len() < n {
            return;
        }
        // The analysis hears the mean of the channels; the audio is left as it is.
        for i in 0..n {
            let mut s = 0.0f32;
            for c in 0..chans {
                s += block.channel_mut(c)[i];
            }
            self.mono[i] = s / chans as f32;
        }
        let mono = std::mem::take(&mut self.mono);
        self.hear(&mono[..n], p);
        self.mono = mono;
        block.set_meter(HZ_SLOT, self.tracker.frequency());
        block.set_meter(CLARITY_SLOT, self.tracker.clarity());
        block.set_meter(
            SHOWS_POLY_SLOT,
            f32::from(u8::from(self.display_mode(p) == Mode::Poly)),
        );
        block.set_meter(STRINGS_SLOT, self.poly.num_strings() as f32);
        for s in 0..MAX_STRINGS {
            let r = self.poly.reading(s);
            block.set_meter(string_slot(s, 0), f32::from(u8::from(r.heard)));
            block.set_meter(string_slot(s, 1), r.hz);
            block.set_meter(string_slot(s, 2), r.level);
            block.set_meter(string_slot(s, 3), r.target_hz);
            block.set_meter(string_slot(s, 4), f32::from(u8::from(r.shared)));
        }
    }
}
