//! The octaver (C++ `OctaverDevice`): the analog octave divider. The mono sum, low passed twice at
//! TRACKING so only the fundamental crosses zero, drives a comparator with hysteresis; each upward
//! crossing flips a square wave an octave down, and every second flip one two octaves down. The
//! squares are scaled by the input's envelope (2 ms up, 120 ms down), gated, and low passed twice at
//! TONE (half of it for the lower one). No tracking in the audio path, so no latency; the pitch
//! tracker only tells the editor what it is dividing.
//!
//! Class A: our own DSP; the read-out's tracker is class
//! B (`pitch_tracker.rs`), which no output depends on.

use zonus_device_sdk::{Block, DeviceDef, ParamSpec, Processor};
use zonus_dsp::contract::mul_add as fma;

use crate::db::db_to_gain;
use crate::pitch_tracker::PitchTracker;

pub mod editor;

pub const DIRECT: usize = 0;
pub const OCT1: usize = 1;
pub const OCT2: usize = 2;
pub const TRACK: usize = 3;
pub const TONE: usize = 4;
pub const GATE: usize = 5;
pub const OUTPUT: usize = 6;

/// The metering slots: whether this block divided, the input's envelope, the tracked note and how
/// clearly it was heard.
pub const DIVIDING_SLOT: usize = 0;
pub const LEVEL_SLOT: usize = 1;
pub const HZ_SLOT: usize = 2;
pub const CLARITY_SLOT: usize = 3;

static PARAMS: [ParamSpec; 7] = [
    ParamSpec::float("direct", "Direct", -60.0, 6.0, 0.0)
        .with_step(0.1)
        .with_unit("dB"),
    ParamSpec::float("oct1", "Octave 1", -60.0, 6.0, -4.0)
        .with_step(0.1)
        .with_unit("dB"),
    ParamSpec::float("oct2", "Octave 2", -60.0, 6.0, -60.0)
        .with_step(0.1)
        .with_unit("dB"),
    ParamSpec::float("track", "Tracking", 80.0, 1200.0, 320.0)
        .with_step(1.0)
        .with_skew(0.5)
        .with_unit("Hz"),
    ParamSpec::float("tone", "Tone", 200.0, 8000.0, 1800.0)
        .with_step(1.0)
        .with_skew(0.4)
        .with_unit("Hz"),
    ParamSpec::float("gate", "Gate", -70.0, -20.0, -48.0)
        .with_step(0.5)
        .with_unit("dB"),
    ParamSpec::float("output", "Output", -24.0, 12.0, 0.0)
        .with_step(0.1)
        .with_unit("dB"),
];

pub static DEF: DeviceDef = DeviceDef {
    id: "octaver",
    name: "Octaver",
    category: "Modulation",
    features: &["audio-effect", "stereo"],
    params: &PARAMS,
    presets: Some(include_str!("../../../../resources/presets/octaver.json")),
    create: || Box::new(Octaver::default()),
    editor: Some(&editor::EDITOR),
    meter_slots: 4,
    ..DeviceDef::DEFAULTS
};

pub fn tracking_hz(p: &[f64]) -> f32 {
    (p[TRACK] as f32).clamp(80.0, 1200.0)
}

pub fn tone_hz(p: &[f64]) -> f32 {
    (p[TONE] as f32).clamp(200.0, 8000.0)
}

pub fn gate_db(p: &[f64]) -> f32 {
    (p[GATE] as f32).clamp(-70.0, -20.0)
}

/// A level knob's gain: off at its bottom.
pub fn level_gain(db: f32) -> f32 {
    if db <= -59.5 { 0.0 } else { db_to_gain(db) }
}

/// A one-pole low pass; twice in a row it is the two-pole the divider rests on.
#[derive(Clone, Copy, Debug)]
struct OnePole {
    coef: f32,
    state: f32,
}

impl Default for OnePole {
    fn default() -> Self {
        Self {
            coef: 0.1,
            state: 0.0,
        }
    }
}

impl OnePole {
    fn set(&mut self, hz: f32, sr: f64) {
        let hz = f64::from(hz).clamp(10.0, sr * 0.45);
        self.coef = (1.0 - (-std::f64::consts::TAU * hz / sr).exp()) as f32;
    }
    fn process(&mut self, x: f32) -> f32 {
        self.state = fma(self.coef, x - self.state, self.state);
        self.state
    }
}

#[derive(Default)]
pub struct Octaver {
    sr: f64,
    max_block: usize,
    track: [OnePole; 2],
    tone1: [OnePole; 2],
    tone2: [OnePole; 2],
    env: f32,
    above: bool,
    flip1: bool,
    flip2: bool,
    mono: Vec<f32>,
    tracker: PitchTracker,
}

impl Processor for Octaver {
    fn activate(&mut self, sample_rate: f64, max_frames: u32) {
        self.sr = if sample_rate > 0.0 {
            sample_rate
        } else {
            48_000.0
        };
        self.max_block = (max_frames as usize).max(1);
        self.track = Default::default();
        self.tone1 = Default::default();
        self.tone2 = Default::default();
        self.env = 0.0;
        self.above = false;
        self.flip1 = false;
        self.flip2 = false;
        self.mono = vec![0.0; self.max_block];
        self.tracker.prepare(self.sr);
        self.tracker.reset();
    }

    fn process(&mut self, block: &mut Block, p: &[f64]) {
        let chans = block.channels().min(2);
        let n = block.frames();
        if chans == 0 || n == 0 || self.mono.len() < n {
            return;
        }
        let sr = self.sr;
        let (track, tone) = (tracking_hz(p), tone_hz(p));
        for f in &mut self.track {
            f.set(track, sr);
        }
        for f in &mut self.tone1 {
            f.set(tone, sr);
        }
        for f in &mut self.tone2 {
            f.set(tone * 0.5, sr);
        }
        let g_direct = level_gain(p[DIRECT] as f32);
        let g_oct1 = level_gain(p[OCT1] as f32);
        let g_oct2 = level_gain(p[OCT2] as f32);
        let trim = db_to_gain(p[OUTPUT] as f32);
        let gate_amp = db_to_gain(gate_db(p));
        let attack = (1.0 - (-1.0 / (0.002 * sr)).exp()) as f32;
        let release = (1.0 - (-1.0 / (0.120 * sr)).exp()) as f32;
        let mut divided = false;
        for i in 0..n {
            let in_l = block.channel_mut(0)[i];
            let in_r = if chans > 1 {
                block.channel_mut(1)[i]
            } else {
                in_l
            };
            let m = 0.5 * (in_l + in_r);
            self.mono[i] = m;
            let rectified = m.abs();
            let k = if rectified > self.env {
                attack
            } else {
                release
            };
            self.env = fma(rectified - self.env, k, self.env);
            let first = self.track[0].process(m);
            let tracked = self.track[1].process(first);
            let open = self.env > gate_amp;
            if !open {
                self.above = false;
            } else {
                let hyst = 0.05 * self.env;
                if !self.above && tracked > hyst {
                    self.above = true;
                    self.flip1 = !self.flip1;
                    if self.flip1 {
                        self.flip2 = !self.flip2;
                    }
                    divided = true;
                } else if self.above && tracked < -hyst {
                    self.above = false;
                }
            }
            let scale = if open { self.env } else { 0.0 };
            let sq1 = if self.flip1 { 1.0 } else { -1.0 } * scale;
            let sq2 = if self.flip2 { 1.0 } else { -1.0 } * scale;
            let a = self.tone1[0].process(sq1);
            let shaped1 = self.tone1[1].process(a);
            let b = self.tone2[0].process(sq2);
            let shaped2 = self.tone2[1].process(b);
            let subs = fma(shaped1, g_oct1, shaped2 * g_oct2);
            block.channel_mut(0)[i] = fma(in_l, g_direct, subs) * trim;
            if chans > 1 {
                block.channel_mut(1)[i] = fma(in_r, g_direct, subs) * trim;
            }
        }
        self.tracker.process(&self.mono[..n]);
        block.set_meter(DIVIDING_SLOT, if divided { 1.0 } else { 0.0 });
        block.set_meter(LEVEL_SLOT, self.env);
        block.set_meter(HZ_SLOT, self.tracker.frequency());
        block.set_meter(CLARITY_SLOT, self.tracker.clarity());
    }
}
