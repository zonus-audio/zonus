//! The filter (C++ `FilterDevice`): a resonant low, band or high pass whose cutoff something moves,
//! and with the sweep driven by the signal's own level, an auto-wah. One device, because the
//! machine is the same filter in every case and only what moves the cutoff changes:
//!
//! - **Manual**: the cutoff knob is the heel and `range` octaves above it the toe; `pedal` is the
//!   foot, smoothed so a controller's 128 steps do not click.
//! - **Envelope**: the cutoff follows the input's level (or the sidechain's), linked across the
//!   channels; `sens` is the level that opens it fully, -60 dB shuts it.
//! - **LFO**: a periodic sweep.
//!
//! The filter is a topology-preserving state-variable filter, so its cutoff can move every sample.
//!
//! Class B: Zavalishin's TPT state-variable
//! filter ([`Tpt`]) and the textbook follower (`dynamics::envelope`). The rest is the C++
//! arithmetic, and where clang fused a multiply into an add, so does the port.

use zonus_device_sdk::{Block, DeviceDef, ParamSpec, Processor};
use zonus_dsp::contract::mul_add as fma;

use crate::compressor::gain_to_db;
use crate::dynamics::detector::{self, Detector};
use crate::dynamics::envelope::Envelope;

pub mod editor;

pub const MIN_HZ: f32 = 60.0;
pub const MAX_HZ: f32 = 12_000.0;
/// How long the pedal takes to cover ~63 % of a move.
pub const PEDAL_SMOOTHING_SECONDS: f32 = 0.008;

pub const SOURCES: [&str; 3] = ["Manual", "Envelope", "LFO"];
pub const SHAPES: [&str; 3] = ["Low Pass", "Band Pass", "High Pass"];

pub const SOURCE: usize = 0;
pub const SHAPE: usize = 1;
pub const CUTOFF: usize = 2;
pub const RESO: usize = 3;
pub const RANGE: usize = 4;
pub const SENS: usize = 5;
pub const ATTACK: usize = 6;
pub const RELEASE: usize = 7;
pub const RATE: usize = 8;
pub const MIX: usize = 9;
pub const SC_FREQ: usize = 10;
pub const SC_LISTEN: usize = 11;
pub const SC_EXT: usize = 12;
pub const PEDAL: usize = 13;
pub const DRY_MUTE: usize = 14;

/// The metering slots: where the cutoff sits now (Hz), and the detector's level in the last block
/// (dBFS, -100 outside the envelope source).
pub const CUTOFF_SLOT: usize = 0;
pub const DETECTOR_SLOT: usize = 1;

const SIDECHAIN: [ParamSpec; 3] = detector::params();

static PARAMS: [ParamSpec; 15] = [
    ParamSpec::choice("source", "Sweep", &SOURCES, 1),
    ParamSpec::choice("shape", "Shape", &SHAPES, 1),
    ParamSpec::float("cutoff", "Cutoff", MIN_HZ as f64, MAX_HZ as f64, 300.0)
        .with_skew(0.3)
        .with_unit("Hz"),
    ParamSpec::float("reso", "Resonance", 0.0, 1.0, 0.55).with_step(0.001),
    ParamSpec::float("range", "Range", 0.0, 5.0, 3.0).with_step(0.01),
    ParamSpec::float("sens", "Sensitivity", -48.0, 0.0, -24.0)
        .with_step(0.1)
        .with_unit("dB"),
    ParamSpec::float("attack", "Attack", 0.1, 200.0, 8.0)
        .with_step(0.01)
        .with_skew(0.4)
        .with_unit("ms"),
    ParamSpec::float("release", "Release", 5.0, 1000.0, 120.0)
        .with_step(0.1)
        .with_skew(0.4)
        .with_unit("ms"),
    ParamSpec::float("rate", "Rate", 0.02, 12.0, 1.5)
        .with_skew(0.35)
        .with_unit("Hz"),
    ParamSpec::float("mix", "Mix", 0.0, 1.0, 1.0).with_step(0.001),
    SIDECHAIN[0],
    SIDECHAIN[1],
    SIDECHAIN[2],
    // Appended in C++ after the detector's, a parameter of its own rather than a fourth source
    // (a choice's normalised value moves when one is appended).
    ParamSpec::float("pedal", "Pedal", 0.0, 1.0, 0.0).with_step(0.001),
    ParamSpec::bool("drymute", "Mute Dry", false),
];

pub static DEF: DeviceDef = DeviceDef {
    id: "filter",
    name: "Filter",
    category: "EQ",
    features: &["audio-effect", "filter", "stereo"],
    params: &PARAMS,
    presets: Some(include_str!("../../../../resources/presets/filter.json")),
    create: || Box::new(Filter::default()),
    editor: Some(&editor::EDITOR),
    sidechains: &["Sidechain"],
    // Only while the envelope drives the sweep: an external feed means nothing to the others.
    sidechain_in_use: Some(|p, input| {
        input == 0 && p[SC_EXT] as f32 > 0.5 && source_of(p[SOURCE]) == Source::Envelope
    }),
    meter_slots: 2,
    ..DeviceDef::DEFAULTS
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Source {
    Manual,
    Envelope,
    Lfo,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Shape {
    LowPass,
    BandPass,
    HighPass,
}

/// The source a value names (C++ `getSource`: truncated, clamped).
pub fn source_of(v: f64) -> Source {
    match (v as f32 as i32).clamp(0, 2) {
        0 => Source::Manual,
        1 => Source::Envelope,
        _ => Source::Lfo,
    }
}

pub fn shape_of(v: f64) -> Shape {
    match (v as f32 as i32).clamp(0, 2) {
        0 => Shape::LowPass,
        1 => Shape::BandPass,
        _ => Shape::HighPass,
    }
}

/// The Q the resonance knob comes to: 0.7 (gentle) to 12 (on the edge of ringing), skewed so the
/// useful top is not crushed into the knob's last degrees.
pub fn resonance_to_q(reso: f32) -> f32 {
    fma(reso.clamp(0.0, 1.0).powf(1.6), 12.0 - 0.7, 0.7)
}

/// The state-variable filter by the topology-preserving transform (V. Zavalishin, "The Art of VA
/// Filter Design", ch. 3): `hp = (x - (2R + g) s1 - s2) / (1 + 2R g + g^2)`, then the two
/// trapezoidal integrators, `2R = 1 / Q`. Its cutoff may move every sample.
#[derive(Clone, Copy, Debug, Default)]
pub struct Tpt {
    g: f32,
    r2: f32,
    h: f32,
    s: [[f32; 2]; 2],
}

impl Tpt {
    pub fn set_resonance(&mut self, q: f32) {
        self.r2 = 1.0 / q;
        self.update_h();
    }

    pub fn set_cutoff(&mut self, sr: f64, hz: f32) {
        self.g = (std::f64::consts::PI * f64::from(hz) / sr).tan() as f32;
        self.update_h();
    }

    fn update_h(&mut self) {
        self.h = 1.0 / (fma(self.r2, self.g, 1.0) + self.g * self.g);
    }

    pub fn reset(&mut self) {
        self.s = [[0.0; 2]; 2];
    }

    /// One sample of `channel`, its `shape` output.
    pub fn process(&mut self, channel: usize, x: f32, shape: Shape) -> f32 {
        let (g, h) = (self.g, self.h);
        let [s1, s2] = &mut self.s[channel];
        let hp = h * (fma(-*s1, g + self.r2, x) - *s2);
        let bp = fma(hp, g, *s1);
        *s1 = fma(hp, g, bp);
        let lp = fma(bp, g, *s2);
        *s2 = fma(bp, g, lp);
        match shape {
            Shape::LowPass => lp,
            Shape::BandPass => bp,
            Shape::HighPass => hp,
        }
    }
}

#[derive(Default)]
pub struct Filter {
    sr: f64,
    filter: Tpt,
    envelope: Envelope,
    detector: Detector,
    lfo_phase: f64,
    pedal_now: f32,
    pedal_coeff: f32,
}

impl Processor for Filter {
    fn activate(&mut self, sample_rate: f64, _: u32) {
        self.sr = if sample_rate > 0.0 {
            sample_rate
        } else {
            48_000.0
        };
        self.filter = Tpt::default();
        // One follower: the sweep is linked across the channels.
        self.envelope.prepare(self.sr, 1);
        self.detector.prepare(self.sr, 2);
        self.lfo_phase = 0.0;
        self.pedal_coeff = 1.0 - (-1.0 / (PEDAL_SMOOTHING_SECONDS * self.sr as f32)).exp();
    }

    fn prime(&mut self, p: &[f64]) {
        // Where the pedal is, not a sweep to it.
        self.pedal_now = (p[PEDAL] as f32).clamp(0.0, 1.0);
    }

    fn reset(&mut self) {
        self.filter.reset();
        self.envelope.reset();
        self.lfo_phase = 0.0;
    }

    fn process(&mut self, block: &mut Block, p: &[f64]) {
        let chans = block.channels().min(2);
        let n = block.frames();
        if chans == 0 || n == 0 {
            return;
        }
        let at = |k: usize| p[k] as f32;
        let src = source_of(p[SOURCE]);
        let shape = shape_of(p[SHAPE]);
        let base = at(CUTOFF).clamp(MIN_HZ, MAX_HZ);
        let span = at(RANGE);
        let wet = at(MIX);
        let dry = (1.0 - wet) * if at(DRY_MUTE) >= 0.5 { 0.0 } else { 1.0 };
        let nyq = (self.sr * 0.45) as f32;
        self.filter.set_resonance(resonance_to_q(at(RESO)));
        self.detector
            .begin_block(at(SC_FREQ), at(SC_LISTEN), at(SC_EXT));
        let monitor = self.detector.listening && src == Source::Envelope;
        self.envelope.set_attack_ms(at(ATTACK));
        self.envelope.set_release_ms(at(RELEASE));
        let sens_db = at(SENS);
        let lfo_inc = at(RATE) / self.sr as f32;
        let pedal_target = at(PEDAL).clamp(0.0, 1.0);
        // Only Manual has a foot on it; elsewhere the position follows, so coming back to Manual
        // finds the pedal where it is.
        if src != Source::Manual {
            self.pedal_now = pedal_target;
        }
        let mut max_env = 0.0f32;
        let mut last = base;
        for i in 0..n {
            let mut det = 0.0f32;
            let openness = match src {
                Source::Envelope => {
                    let mut peak = 0.0f32;
                    for ch in 0..chans {
                        let side = Detector::side(block, ch, i);
                        let d = self.detector.feed(ch, block.channel_mut(ch)[i], side);
                        if ch == 0 {
                            det = d;
                        }
                        peak = peak.max(d.abs());
                    }
                    let env = self.envelope.process(0, peak);
                    max_env = max_env.max(env);
                    let env_db = gain_to_db(env, -100.0);
                    ((env_db + 60.0) / (sens_db + 60.0).max(1.0)).clamp(0.0, 1.0)
                }
                Source::Lfo => {
                    let s = (self.lfo_phase * std::f64::consts::TAU).sin() as f32;
                    let o = fma(0.5, s, 0.5);
                    self.lfo_phase += f64::from(lfo_inc);
                    if self.lfo_phase >= 1.0 {
                        self.lfo_phase -= 1.0;
                    }
                    o
                }
                Source::Manual => {
                    self.pedal_now = fma(
                        self.pedal_coeff,
                        pedal_target - self.pedal_now,
                        self.pedal_now,
                    );
                    self.pedal_now
                }
            };
            let f = (base * 2.0f32.powf(span * openness)).clamp(20.0, nyq);
            self.filter.set_cutoff(self.sr, f);
            last = f;
            for ch in 0..chans {
                let x = block.channel_mut(ch)[i];
                let y = self.filter.process(ch, x, shape);
                block.channel_mut(ch)[i] = if monitor { det } else { fma(x, dry, y * wet) };
            }
        }
        block.set_meter(CUTOFF_SLOT, last);
        block.set_meter(
            DETECTOR_SLOT,
            if src == Source::Envelope {
                gain_to_db(max_env, -100.0)
            } else {
                -100.0
            },
        );
    }
}
