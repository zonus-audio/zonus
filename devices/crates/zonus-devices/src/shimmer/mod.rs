//! The shimmer (C++ `ShimmerDevice`): a reverb whose feedback is pitch-shifted, so each pass
//! round the loop comes back an interval higher (or lower) and the tail climbs. The loop runs in
//! 64-sample chunks: the input plus the last chunk's feedback into a fully wet Freeverb
//! (`reverb::Room`), its output through the grain shifter (`zonus-fx::shimmer::PitchShifter`, the
//! C++ `PitchShifter`), the loop's low and high cut, and a `tanh` that keeps any feedback bounded.
//!
//! Class B: the room is Freeverb from its published
//! algorithm and the cuts are the cookbook's.

use zonus_device_sdk::{Block, DeviceDef, ParamSpec, Processor};
use zonus_dsp::contract::mul_add as fma;
use zonus_fx::shimmer::PitchShifter;

use crate::delay::audible_passes;
use crate::eq::{Pass, Tdf2, pass};
use crate::reverb::Room;

pub mod editor;

const LOW_CUT_OFF_HZ: f32 = 20.5;
const HIGH_CUT_OFF_HZ: f32 = 19_500.0;
pub const MAX_FEEDBACK: f32 = 0.92;
const MAX_ROOM: f32 = 0.92;
const LOOP_SCALE: f32 = 0.55;
const CHUNK: usize = 64;

pub const SHIFT: usize = 0;
pub const FEEDBACK: usize = 1;
pub const SIZE: usize = 2;
pub const DAMPING: usize = 3;
pub const LOW_CUT: usize = 4;
pub const HIGH_CUT: usize = 5;
pub const WIDTH: usize = 6;
pub const MIX: usize = 7;
pub const DRY_MUTE: usize = 8;

static PARAMS: [ParamSpec; 9] = [
    ParamSpec::float("shift", "Shift", -24.0, 24.0, 12.0)
        .with_step(1.0)
        .with_unit("st"),
    ParamSpec::float("feedback", "Feedback", 0.0, MAX_FEEDBACK as f64, 0.55).with_step(0.001),
    ParamSpec::float("size", "Size", 0.0, 1.0, 0.8).with_step(0.001),
    ParamSpec::float("damping", "Damping", 0.0, 1.0, 0.4).with_step(0.001),
    ParamSpec::float("lowcut", "Low Cut", 20.0, 2000.0, 220.0)
        .with_step(1.0)
        .with_skew(0.35)
        .with_unit("Hz"),
    ParamSpec::float("highcut", "High Cut", 500.0, 20_000.0, 7000.0)
        .with_step(1.0)
        .with_skew(0.35)
        .with_unit("Hz"),
    ParamSpec::float("width", "Width", 0.0, 1.0, 1.0).with_step(0.001),
    ParamSpec::float("mix", "Mix", 0.0, 1.0, 0.4).with_step(0.001),
    ParamSpec::bool("drymute", "Mute Dry", false),
];

pub static DEF: DeviceDef = DeviceDef {
    id: "shimmer",
    name: "Shimmer",
    category: "Time",
    features: &["audio-effect", "reverb", "stereo"],
    params: &PARAMS,
    presets: Some(include_str!("../../../../resources/presets/shimmer.json")),
    create: || Box::new(Shimmer::default()),
    editor: Some(&editor::EDITOR),
    tail: Some(tail_seconds),
    ..DeviceDef::DEFAULTS
};

/// How many passes round the loop are still worth hearing.
pub fn passes(p: &[f64]) -> i32 {
    audible_passes(p[FEEDBACK] as f32, 1.0, 0.02, 24)
}

/// A room's decay a pass.
pub fn tail_seconds(p: &[f64]) -> f64 {
    f64::from(1.0 + 6.0 * p[SIZE] as f32) * f64::from(passes(p).max(1))
}

#[derive(Default)]
pub struct Shimmer {
    sr: f64,
    channels: usize,
    room: Room,
    shifter: PitchShifter,
    low_cut: [Tdf2; 2],
    high_cut: [Tdf2; 2],
    tail: Vec<[f32; CHUNK]>,
}

impl Processor for Shimmer {
    fn configure(&mut self, main_channels: usize) {
        self.channels = main_channels.clamp(1, 2);
    }

    fn activate(&mut self, sample_rate: f64, _: u32) {
        self.sr = sample_rate;
        if self.channels == 0 {
            self.channels = 2;
        }
        self.room.prepare(sample_rate);
        self.shifter = PitchShifter::default();
        self.shifter.prepare(sample_rate, 80.0);
        self.low_cut = Default::default();
        self.high_cut = Default::default();
        self.tail = vec![[0.0; CHUNK]; 2];
    }

    fn process(&mut self, block: &mut Block, p: &[f64]) {
        let chans = block.channels().min(self.channels);
        let n = block.frames();
        if self.sr <= 0.0 || chans == 0 || n == 0 || self.tail.len() < 2 {
            return;
        }
        let at = |k: usize| p[k] as f32;
        let wet = at(MIX);
        let dry = (1.0 - wet) * if at(DRY_MUTE) >= 0.5 { 0.0 } else { 1.0 };
        let fb = at(FEEDBACK).clamp(0.0, MAX_FEEDBACK);
        self.room
            .set(at(SIZE) * MAX_ROOM, at(DAMPING), at(WIDTH), 1.0, 0.0);
        self.shifter.set_semitones(at(SHIFT));
        let (lc, hc) = (at(LOW_CUT), at(HIGH_CUT));
        let filtering = lc > LOW_CUT_OFF_HZ || hc < HIGH_CUT_OFF_HZ;
        if filtering {
            let top = (self.sr * 0.45) as f32;
            let q = std::f32::consts::FRAC_1_SQRT_2;
            let hp = pass(Pass::High, self.sr, lc.clamp(20.0, top), q);
            let lp = pass(Pass::Low, self.sr, hc.clamp(20.0, top), q);
            for ch in 0..self.channels {
                self.low_cut[ch].c = hp;
                self.high_cut[ch].c = lp;
            }
        }
        let mut lp = [[0.0f32; CHUNK]; 2];
        let mut start = 0;
        while start < n {
            let len = CHUNK.min(n - start);
            for ch in 0..chans {
                for i in 0..len {
                    lp[ch][i] = block.channel_mut(ch)[start + i] + self.tail[ch][i];
                }
            }
            if chans == 1 {
                self.room.process_mono(&mut lp[0][..len]);
            } else {
                let (l, r) = lp.split_at_mut(1);
                self.room.process_stereo(&mut l[0][..len], &mut r[0][..len]);
            }
            for ch in 0..chans {
                for i in 0..len {
                    let mut v = self.shifter.process(ch, lp[ch][i]);
                    if filtering {
                        v = self.high_cut[ch].process(self.low_cut[ch].process(v));
                    }
                    self.tail[ch][i] = (v * fb * LOOP_SCALE).tanh();
                }
            }
            for ch in 0..chans {
                for i in 0..len {
                    let x = &mut block.channel_mut(ch)[start + i];
                    *x = fma(*x, dry, lp[ch][i] * wet);
                }
            }
            start += len;
        }
    }
}
