//! Dynamic distortion (C++ `DynamicDistortionDevice`): an EQ band boosts before the shaper and cuts
//! by the same amount after it, so below the clipping point the two cancel and the device is
//! transparent, and above it the boosted band clips first: distortion that follows a frequency.
//! The shaper is the saturation's seven characters (`zonus-fx::saturation`), level-matched at a
//! reference so DRIVE changes the colour rather than the loudness.
//!
//! Class B: the band's coefficients are the
//! cookbook's (`zonus-dsp::biquad`); the rest is the C++ arithmetic.

use zonus_device_sdk::{Block, DeviceDef, ParamSpec, Processor};
use zonus_dsp::biquad::{Biquad, Coefficients};
use zonus_dsp::contract::mul_add as fma;
use zonus_fx::saturation::{Character, saturate};

use crate::db::db_to_gain;

pub mod editor;

pub const SHAPE: usize = 0;
pub const FTYPE: usize = 1;
pub const FFREQ: usize = 2;
pub const FQ: usize = 3;
pub const FGAIN: usize = 4;
pub const DRIVE: usize = 5;
pub const BIAS: usize = 6;
pub const MONO: usize = 7;
pub const MIX: usize = 8;
pub const OUTPUT: usize = 9;
pub const DRY_MUTE: usize = 10;

pub const SHAPES: [&str; 7] = [
    "Tape",
    "Tube",
    "Overdrive",
    "Diode",
    "Distortion",
    "Fuzz",
    "Fold",
];
pub const FILTER_TYPES: [&str; 3] = ["Low Shelf", "Peak", "High Shelf"];
pub const CHANNELS: [&str; 2] = ["Stereo", "Mono"];

/// The metering slot: the loudest the shaper's input got in the last block (linear).
pub const PEAK_SLOT: usize = 0;

/// The level the automatic gain matches at.
const REFERENCE: f32 = 0.3;

static PARAMS: [ParamSpec; 11] = [
    ParamSpec::choice("shape", "Clip Shape", &SHAPES, 3),
    ParamSpec::choice("ftype", "Filter Type", &FILTER_TYPES, 1),
    ParamSpec::float("ffreq", "Frequency", 20.0, 20_000.0, 900.0)
        .with_skew(0.25)
        .with_unit("Hz"),
    ParamSpec::float("fq", "Q", 0.2, 10.0, 0.9)
        .with_step(0.01)
        .with_skew(0.5),
    ParamSpec::float("fgain", "Filter Gain", -24.0, 24.0, 12.0)
        .with_step(0.1)
        .with_unit("dB"),
    ParamSpec::float("drive", "Drive", 0.0, 48.0, 12.0)
        .with_step(0.1)
        .with_unit("dB"),
    ParamSpec::float("bias", "Bias", -1.0, 1.0, 0.0).with_step(0.001),
    ParamSpec::choice("mono", "Channels", &CHANNELS, 0),
    ParamSpec::float("mix", "Mix", 0.0, 1.0, 1.0).with_step(0.001),
    ParamSpec::float("output", "Output", -24.0, 12.0, 0.0)
        .with_step(0.1)
        .with_unit("dB"),
    ParamSpec::bool("drymute", "Mute Dry", false),
];

pub static DEF: DeviceDef = DeviceDef {
    id: "dyndist",
    name: "Dynamic Distortion",
    category: "Colour",
    features: &["audio-effect", "distortion", "stereo"],
    params: &PARAMS,
    presets: Some(include_str!("../../../../resources/presets/dyndist.json")),
    create: || Box::new(DynDist::default()),
    editor: Some(&editor::EDITOR),
    meter_slots: 1,
    ..DeviceDef::DEFAULTS
};

/// The band as the parameters set it: (type 0..2, Hz, Q, dB), clamped as the C++ clamps.
pub fn emphasis(p: &[f64]) -> (i32, f32, f32, f32) {
    (
        (p[FTYPE] as f32 as i32).clamp(0, 2),
        (p[FFREQ] as f32).clamp(20.0, 20_000.0),
        (p[FQ] as f32).clamp(0.1, 20.0),
        (p[FGAIN] as f32).clamp(-24.0, 24.0),
    )
}

/// The band's coefficients at `sr`, `gain_db` its gain (the cookbook's shelves and peak).
pub fn band(kind: i32, hz: f32, q: f32, gain_db: f32, sr: f64) -> Coefficients {
    let f = f64::from(hz).clamp(20.0, sr * 0.49);
    let q = f64::from(q.max(0.1));
    let g = f64::from(gain_db);
    match kind {
        0 => Coefficients::low_shelf(sr, f, q, g),
        2 => Coefficients::high_shelf(sr, f, q, g),
        _ => Coefficients::peak(sr, f, q, g),
    }
}

pub fn character(p: &[f64]) -> Character {
    Character::from_index((p[SHAPE] as f32 as i32).clamp(0, 6))
}

pub fn drive_db(p: &[f64]) -> f32 {
    (p[DRIVE] as f32).clamp(0.0, 48.0)
}

pub fn bias(p: &[f64]) -> f32 {
    (p[BIAS] as f32).clamp(-1.0, 1.0)
}

pub struct DynDist {
    sr: f64,
    pre: [Biquad; 2],
    post: [Biquad; 2],
}

impl Default for DynDist {
    fn default() -> Self {
        Self {
            sr: 48_000.0,
            pre: [Biquad::default(); 2],
            post: [Biquad::default(); 2],
        }
    }
}

impl Processor for DynDist {
    fn activate(&mut self, sample_rate: f64, _: u32) {
        *self = Self {
            sr: if sample_rate > 0.0 {
                sample_rate
            } else {
                48_000.0
            },
            ..Self::default()
        };
    }

    fn process(&mut self, block: &mut Block, p: &[f64]) {
        let chans = block.channels().min(2);
        let n = block.frames();
        if chans == 0 || n == 0 {
            return;
        }
        let (kind, hz, q, gain) = emphasis(p);
        let (boost, cut) = (
            band(kind, hz, q, gain, self.sr),
            band(kind, hz, q, -gain, self.sr),
        );
        for ch in 0..2 {
            self.pre[ch].c = boost;
            self.post[ch].c = cut;
        }
        let c = character(p);
        let g = db_to_gain(drive_db(p));
        let b = bias(p);
        let wet = (p[MIX] as f32).clamp(0.0, 1.0);
        let dry = (1.0 - wet) * if p[DRY_MUTE] as f32 >= 0.5 { 0.0 } else { 1.0 };
        let trim = db_to_gain(p[OUTPUT] as f32);
        let summed = p[MONO] as f32 > 0.5;
        let shaped = (saturate(c, REFERENCE * g, b) - saturate(c, 0.0, b)).abs();
        let makeup = if shaped > 1.0e-4 {
            REFERENCE / shaped
        } else {
            1.0
        };
        let zero = saturate(c, 0.0, b);
        let mut peak = 0.0f32;
        for i in 0..n {
            let in_l = block.channel_mut(0)[i];
            let in_r = if chans > 1 {
                block.channel_mut(1)[i]
            } else {
                in_l
            };
            let src_l = if summed { 0.5 * (in_l + in_r) } else { in_l };
            let src_r = if summed { src_l } else { in_r };
            let em_l = self.pre[0].process(src_l);
            let em_r = self.pre[1].process(src_r);
            peak = peak.max(em_l.abs()).max(em_r.abs());
            let wet_l = self.post[0].process((saturate(c, em_l * g, b) - zero) * makeup);
            let wet_r = self.post[1].process((saturate(c, em_r * g, b) - zero) * makeup);
            block.channel_mut(0)[i] = fma(in_l, dry, wet_l * wet) * trim;
            if chans > 1 {
                block.channel_mut(1)[i] = fma(in_r, dry, wet_r * wet) * trim;
            }
        }
        block.set_meter(PEAK_SLOT, peak);
    }
}
