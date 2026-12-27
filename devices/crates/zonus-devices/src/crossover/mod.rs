//! The two-way crossover (C++ `CrossoverDevice`): a fourth-order Linkwitz-Riley split, each input
//! side's low and high half with its own level and position in the field. The halves land in the
//! ordinary stereo output, so sending them to two amplifiers is a setting (low hard left, high hard
//! right), not a second output. With every level at unity and each half on its own side the device
//! is a wire in everything but phase: the two halves sum to an all-pass.
//!
//! Class B: the split is `zonus-dsp`'s
//! Linkwitz-Riley (the multiband's); the
//! routing is the C++ arithmetic.

use zonus_device_sdk::{Block, DeviceDef, ParamSpec, Processor};
use zonus_dsp::crossover::LinkwitzRiley4;

use crate::db::db_to_gain;

pub mod editor;

pub const MIN_HZ: f32 = 20.0;
pub const MAX_HZ: f32 = 20_000.0;

/// The four things the split produces: each input side's low and high half.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Half {
    LowLeft = 0,
    HighLeft,
    LowRight,
    HighRight,
}

pub const HALVES: [Half; 4] = [
    Half::LowLeft,
    Half::HighLeft,
    Half::LowRight,
    Half::HighRight,
];

impl Half {
    /// What to call it on screen (C++ `halfName`).
    pub fn name(self) -> &'static str {
        ["LOW L", "HIGH L", "LOW R", "HIGH R"][self as usize]
    }

    pub fn is_low(self) -> bool {
        matches!(self, Half::LowLeft | Half::LowRight)
    }
}

pub const FREQ: usize = 0;
/// Half `h`'s level, dB.
pub const fn level(h: Half) -> usize {
    1 + 2 * h as usize
}
/// Half `h`'s pan, -1 (left) .. 1 (right).
pub const fn pan(h: Half) -> usize {
    2 + 2 * h as usize
}
pub const OUTPUT: usize = 9;

/// The metering slots: how much each half carries now, a peak envelope after its level and pan.
pub const SIGNAL_SLOT: usize = 0;

macro_rules! half {
    ($lvl:literal, $pan:literal, $name:literal, $def_pan:expr) => {
        [
            ParamSpec::float($lvl, concat!($name, " Level"), -60.0, 12.0, 0.0)
                .with_step(0.1)
                .with_unit("dB"),
            ParamSpec::float($pan, concat!($name, " Pan"), -1.0, 1.0, $def_pan).with_step(0.001),
        ]
    };
}

const fn all() -> [ParamSpec; 10] {
    let freq = ParamSpec::float("freq", "Frequency", MIN_HZ as f64, MAX_HZ as f64, 800.0)
        .with_skew(0.25)
        .with_unit("Hz");
    // Each half keeps its own side by default, so the device out of the box is a wire.
    let halves = [
        half!("loLlvl", "loLpan", "Low L", -1.0),
        half!("hiLlvl", "hiLpan", "High L", -1.0),
        half!("loRlvl", "loRpan", "Low R", 1.0),
        half!("hiRlvl", "hiRpan", "High R", 1.0),
    ];
    let output = ParamSpec::float("output", "Output", -24.0, 12.0, 0.0)
        .with_step(0.1)
        .with_unit("dB");
    let mut out = [freq; 10];
    let mut h = 0;
    while h < 4 {
        out[1 + 2 * h] = halves[h][0];
        out[2 + 2 * h] = halves[h][1];
        h += 1;
    }
    out[OUTPUT] = output;
    out
}

static PARAMS: [ParamSpec; 10] = all();

pub static DEF: DeviceDef = DeviceDef {
    id: "crossover",
    name: "Crossover",
    category: "EQ",
    features: &["audio-effect", "equalizer", "stereo"],
    params: &PARAMS,
    presets: Some(include_str!("../../../../resources/presets/crossover.json")),
    create: || Box::new(Crossover::default()),
    editor: Some(&editor::EDITOR),
    meter_slots: 4,
    ..DeviceDef::DEFAULTS
};

/// The constant-power pan law (C++ `panGains`): unity at the extremes, 0.707 in the centre.
pub fn pan_gains(p: f32) -> (f32, f32) {
    let angle = (p.clamp(-1.0, 1.0) + 1.0) * 0.25 * std::f32::consts::PI;
    (angle.cos(), angle.sin())
}

/// A fourth-order Linkwitz-Riley magnitude at `hz` for a split at `fc` (C++ `lrMagnitude`):
/// `1 / (1 + x^4)` low, `x^4 / (1 + x^4)` high, with `x = hz / fc`. What the editor draws.
pub fn lr_magnitude(hz: f32, fc: f32, high: bool) -> f32 {
    let x = hz.max(1.0e-6) / fc.max(1.0);
    let x4 = x * x * x * x;
    if high {
        x4 / (1.0 + x4)
    } else {
        1.0 / (1.0 + x4)
    }
}

/// A gain in decibels, never below `floor`.
pub fn gain_to_db(g: f32, floor: f32) -> f32 {
    crate::compressor::gain_to_db(g, floor)
}

/// The split frequency the parameters set.
pub fn crossover_hz(p: &[f64]) -> f32 {
    (p[FREQ] as f32).clamp(MIN_HZ, MAX_HZ)
}

/// The low or the high path's magnitude at `hz`, dB, the louder of its two halves' levels and the
/// output included (C++ `lowResponseDb` / `highResponseDb`); pan moves where a band is, not whether
/// it is there.
pub fn response_db(p: &[f64], hz: f32, high: bool) -> f32 {
    let (a, b) = if high {
        (Half::HighLeft, Half::HighRight)
    } else {
        (Half::LowLeft, Half::LowRight)
    };
    let lvl = (p[level(a)] as f32).max(p[level(b)] as f32);
    gain_to_db(lr_magnitude(hz, crossover_hz(p), high), -120.0) + lvl + p[OUTPUT] as f32
}

#[derive(Default)]
pub struct Crossover {
    sr: f64,
    split: [LinkwitzRiley4; 2],
    env: [f32; 4],
}

impl Processor for Crossover {
    fn activate(&mut self, sample_rate: f64, _: u32) {
        *self = Self::default();
        self.sr = if sample_rate > 0.0 {
            sample_rate
        } else {
            48_000.0
        };
    }

    fn reset(&mut self) {
        self.split.iter_mut().for_each(LinkwitzRiley4::reset);
        self.env = [0.0; 4];
    }

    fn process(&mut self, block: &mut Block, p: &[f64]) {
        let chans = block.channels().min(2);
        let n = block.frames();
        if chans == 0 || n == 0 {
            return;
        }
        let fc = f64::from(crossover_hz(p));
        for s in &mut self.split {
            s.set(self.sr, fc);
        }
        // Level and pan once per block: the whole routing matrix, flattened.
        let mut gl = [0.0f32; 4];
        let mut gr = [0.0f32; 4];
        for h in HALVES {
            let g = db_to_gain(p[level(h)] as f32);
            let (l, r) = pan_gains(p[pan(h)] as f32);
            gl[h as usize] = g * l;
            gr[h as usize] = g * r;
        }
        let trim = db_to_gain(p[OUTPUT] as f32);
        let mut peak = [0.0f32; 4];
        for i in 0..n {
            let in_l = block.channel_mut(0)[i];
            let in_r = if chans > 1 {
                block.channel_mut(1)[i]
            } else {
                in_l
            };
            let (low_l, high_l) = self.split[0].process(in_l);
            let (low_r, high_r) = self.split[1].process(in_r);
            let half = [low_l, high_l, low_r, high_r];
            let (mut out_l, mut out_r) = (0.0f32, 0.0f32);
            for k in 0..4 {
                let l = half[k] * gl[k];
                let r = half[k] * gr[k];
                out_l += l;
                out_r += r;
                peak[k] = peak[k].max(l.abs()).max(r.abs());
            }
            block.channel_mut(0)[i] = out_l * trim;
            if chans > 1 {
                block.channel_mut(1)[i] = out_r * trim;
            }
        }
        // Peak-and-fall, the meter law of the resonator's ring and the vocoder's modulator.
        let release = (-(n as f64) / (0.2 * self.sr)).exp() as f32;
        for k in 0..4 {
            self.env[k] = peak[k].max(self.env[k] * release);
            block.set_meter(SIGNAL_SLOT + k, self.env[k]);
        }
    }
}
