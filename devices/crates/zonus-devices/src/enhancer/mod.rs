//! The enhancer (C++ `EnhancerDevice`): harmonics a plain EQ boost cannot make. A high band and a
//! low band are split off, each driven through an asymmetric tanh (`tanh(drive x + bias) -
//! tanh(bias)`, which adds even harmonics), DC-blocked and added back to the dry signal.
//!
//! Class B: its band filters are
//! the cookbook's second-order Butterworth high and low pass (`zonus-dsp::biquad`). The rest is the C++ arithmetic.
//!
//! As in C++, MUTE DRY has no effect here: the enhancement is always added to the whole dry signal
//! (`dry + mix * added`), so there is no dry share to take away.

use zonus_device_sdk::{Block, DeviceDef, ParamSpec, Processor};
use zonus_dsp::biquad::{BUTTERWORTH_Q, Biquad, Coefficients};
use zonus_dsp::contract::mul_add as fma;

pub mod editor;

pub const HF_FREQ: usize = 0;
pub const HF_AMOUNT: usize = 1;
pub const LF_FREQ: usize = 2;
pub const LF_AMOUNT: usize = 3;
pub const MIX: usize = 4;

/// The metering slots: how much each band adds, smoothed, 0..1, for the editor.
pub const HF_ACTIVITY_SLOT: usize = 0;
pub const LF_ACTIVITY_SLOT: usize = 1;

const HF_DRIVE: f32 = 2.0;
const HF_BIAS: f32 = 0.4;
const LF_DRIVE: f32 = 1.5;
const LF_BIAS: f32 = 0.25;
/// The DC blocker's pole.
const R: f32 = 0.9995;

static PARAMS: [ParamSpec; 6] = [
    ParamSpec::float("hffreq", "HF Freq", 1000.0, 12_000.0, 3000.0)
        .with_skew(0.4)
        .with_unit("Hz"),
    ParamSpec::float("hfamt", "HF Amount", 0.0, 1.0, 0.3).with_step(0.001),
    ParamSpec::float("lffreq", "LF Freq", 40.0, 400.0, 120.0)
        .with_skew(0.5)
        .with_unit("Hz"),
    ParamSpec::float("lfamt", "LF Amount", 0.0, 1.0, 0.2).with_step(0.001),
    ParamSpec::float("mix", "Mix", 0.0, 1.0, 1.0).with_step(0.001),
    ParamSpec::bool("drymute", "Mute Dry", false),
];

pub static DEF: DeviceDef = DeviceDef {
    id: "enhancer",
    name: "Enhancer",
    category: "Colour",
    features: &["audio-effect", "distortion", "stereo"],
    params: &PARAMS,
    presets: Some(include_str!("../../../../resources/presets/enhancer.json")),
    create: || Box::new(Enhancer::default()),
    editor: Some(&editor::EDITOR),
    meter_slots: 2,
    ..DeviceDef::DEFAULTS
};

/// The shaper: an asymmetric soft clip whose even harmonics are the exciter's sheen.
pub fn enhance(x: f32, drive: f32, bias: f32) -> f32 {
    fma(drive, x, bias).tanh() - bias.tanh()
}

pub struct Enhancer {
    sr: f64,
    high_pass: [Biquad; 2],
    low_pass: [Biquad; 2],
    last_hf: f32,
    last_lf: f32,
    dc_x: [f32; 2],
    dc_y: [f32; 2],
    hf_activity: f32,
    lf_activity: f32,
}

impl Default for Enhancer {
    fn default() -> Self {
        Self {
            sr: 48_000.0,
            high_pass: [Biquad::default(); 2],
            low_pass: [Biquad::default(); 2],
            last_hf: -1.0,
            last_lf: -1.0,
            dc_x: [0.0; 2],
            dc_y: [0.0; 2],
            hf_activity: 0.0,
            lf_activity: 0.0,
        }
    }
}

impl Enhancer {
    fn update_filters(&mut self, hf: f32, lf: f32) {
        let clamp = |hz: f32| f64::from(hz).clamp(20.0, self.sr * 0.45);
        if (hf - self.last_hf).abs() > 0.5 {
            let c = Coefficients::high_pass(self.sr, clamp(hf), BUTTERWORTH_Q);
            for f in &mut self.high_pass {
                f.c = c;
            }
            self.last_hf = hf;
        }
        if (lf - self.last_lf).abs() > 0.5 {
            let c = Coefficients::low_pass(self.sr, clamp(lf), BUTTERWORTH_Q);
            for f in &mut self.low_pass {
                f.c = c;
            }
            self.last_lf = lf;
        }
    }
}

/// A meter that jumps up and eases down (C++ `follow`).
fn follow(prev: f32, target: f32) -> f32 {
    if target > prev {
        target
    } else {
        prev * 0.85 + target * 0.15
    }
}

impl Processor for Enhancer {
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

    fn process(&mut self, block: &mut Block, params: &[f64]) {
        self.update_filters(params[HF_FREQ] as f32, params[LF_FREQ] as f32);
        let n = block.frames();
        let chans = block.channels().min(2);
        let hf_gain = params[HF_AMOUNT] as f32 * 0.6;
        let lf_gain = params[LF_AMOUNT] as f32 * 0.6;
        let wet = params[MIX] as f32;
        let (mut hf_sum, mut lf_sum, mut count) = (0.0f32, 0.0f32, 0usize);
        for ch in 0..chans {
            for i in 0..n {
                let dry = block.channel_mut(ch)[i];
                let hi = self.high_pass[ch].process(dry);
                let lo = self.low_pass[ch].process(dry);
                let hf_add = hf_gain * enhance(hi, HF_DRIVE, HF_BIAS);
                let lf_add = lf_gain * enhance(lo, LF_DRIVE, LF_BIAS);
                if ch == 0 {
                    hf_sum += hf_add.abs();
                    lf_sum += lf_add.abs();
                    count += 1;
                }
                let added = hf_add + lf_add;
                let y = fma(R, self.dc_y[ch], added - self.dc_x[ch]);
                self.dc_x[ch] = added;
                self.dc_y[ch] = y;
                block.channel_mut(ch)[i] = fma(wet, y, dry);
            }
        }
        if count > 0 {
            let k = 22.0 * wet;
            self.hf_activity = follow(
                self.hf_activity,
                (k * hf_sum / count as f32).clamp(0.0, 1.0),
            );
            self.lf_activity = follow(
                self.lf_activity,
                (k * lf_sum / count as f32).clamp(0.0, 1.0),
            );
            block.set_meter(HF_ACTIVITY_SLOT, self.hf_activity);
            block.set_meter(LF_ACTIVITY_SLOT, self.lf_activity);
        }
    }
}
