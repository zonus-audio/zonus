//! Dimension (C++ `DimensionDevice`): stereo width in mid/side. The side is scaled by WIDTH (0 is
//! mono, 2 twice as wide), high-passed below BASS so the low end stays centred, and given new
//! content by SPACE: the mid through two short modulated delays a quarter cycle apart, whose
//! difference becomes side, which makes width out of a mono source. A mono bus passes untouched.
//!
//! Class B: the side's high pass
//! is the cookbook's second-order Butterworth high pass (`zonus-dsp::biquad`). The rest is the C++ arithmetic, fused where clang fused it.

use zonus_device_sdk::{Block, DeviceDef, ParamSpec, Processor};
use zonus_dsp::biquad::{BUTTERWORTH_Q, Biquad, Coefficients};
use zonus_dsp::contract::mul_add as fma;
use zonus_dsp::delay_line::FractionalDelayLine;

pub mod editor;

pub const WIDTH: usize = 0;
pub const BASS_MONO: usize = 1;
pub const SPACE: usize = 2;
pub const RATE: usize = 3;
pub const MIX: usize = 4;
pub const DRY_MUTE: usize = 5;

/// The metering slot: the output's correlation, smoothed (1 mono, 0 wide, below 0 out of phase).
pub const CORRELATION_SLOT: usize = 0;

const BASE_MS: f32 = 6.0;
const SWEEP_MS: f32 = 4.0;

static PARAMS: [ParamSpec; 6] = [
    ParamSpec::float("width", "Width", 0.0, 2.0, 1.0).with_step(0.001),
    ParamSpec::float("bassmono", "Bass Mono", 20.0, 400.0, 120.0)
        .with_skew(0.5)
        .with_unit("Hz"),
    ParamSpec::float("space", "Space", 0.0, 1.0, 0.3).with_step(0.001),
    ParamSpec::float("rate", "Rate", 0.05, 2.0, 0.4)
        .with_skew(0.5)
        .with_unit("Hz"),
    ParamSpec::float("mix", "Mix", 0.0, 1.0, 1.0).with_step(0.001),
    ParamSpec::bool("drymute", "Mute Dry", false),
];

pub static DEF: DeviceDef = DeviceDef {
    id: "dimension",
    name: "Dimension",
    category: "Stereo",
    features: &["audio-effect", "stereo"],
    params: &PARAMS,
    presets: Some(include_str!("../../../../resources/presets/dimension.json")),
    create: || Box::new(Dimension::default()),
    editor: Some(&editor::EDITOR),
    meter_slots: 1,
    ..DeviceDef::DEFAULTS
};

pub struct Dimension {
    sr: f64,
    side_high_pass: Biquad,
    last_bass_mono: f32,
    line: FractionalDelayLine,
    lfo_phase: [f64; 2],
    correlation: f32,
}

impl Default for Dimension {
    fn default() -> Self {
        Self {
            sr: 48_000.0,
            side_high_pass: Biquad::default(),
            last_bass_mono: -1.0,
            line: FractionalDelayLine::default(),
            lfo_phase: [0.0, 0.25],
            correlation: 1.0,
        }
    }
}

impl Processor for Dimension {
    fn activate(&mut self, sample_rate: f64, _: u32) {
        let sr = if sample_rate > 0.0 {
            sample_rate
        } else {
            48_000.0
        };
        *self = Self {
            sr,
            ..Self::default()
        };
        self.line.prepare(2, (0.02 * sr).ceil() as usize + 4);
    }

    fn process(&mut self, block: &mut Block, params: &[f64]) {
        let n = block.frames();
        // Width and space mean nothing on a mono bus.
        if block.channels() < 2 || n == 0 {
            return;
        }
        let at = |k: usize| params[k] as f32;
        let (w, sp, wet, bm) = (at(WIDTH), at(SPACE), at(MIX), at(BASS_MONO));
        let dry_c = (1.0 - wet) * if at(DRY_MUTE) >= 0.5 { 0.0 } else { 1.0 };
        if (bm - self.last_bass_mono).abs() > 0.5 {
            self.side_high_pass.c = Coefficients::high_pass(
                self.sr,
                f64::from(bm).clamp(20.0, self.sr * 0.45),
                BUTTERWORTH_Q,
            );
            self.last_bass_mono = bm;
        }
        let bass_mono_on = bm > 20.5;
        let lfo_inc = at(RATE) / self.sr as f32;
        let sr = self.sr as f32;
        let (mut sum_m2, mut sum_s2) = (0.0f64, 0.0f64);
        for i in 0..n {
            let in_l = block.channel_mut(0)[i];
            let in_r = block.channel_mut(1)[i];
            let mid = 0.5 * (in_l + in_r);
            let mut side = 0.5 * (in_l - in_r);
            if bass_mono_on {
                side = self.side_high_pass.process(side);
            }
            if sp > 0.0 {
                self.line.write(0, mid);
                self.line.write(1, mid);
                let delay = |p: f64| {
                    fma(SWEEP_MS, (p * std::f64::consts::TAU).sin() as f32, BASE_MS) * 0.001 * sr
                };
                let dl = self.line.read(0, delay(self.lfo_phase[0]));
                let dr = self.line.read(1, delay(self.lfo_phase[1]));
                side = fma(0.5 * sp, dl - dr, side);
            }
            side *= w;
            let (out_l, out_r) = (mid + side, mid - side);
            let l = fma(in_l, dry_c, out_l * wet);
            let r = fma(in_r, dry_c, out_r * wet);
            block.channel_mut(0)[i] = l;
            block.channel_mut(1)[i] = r;
            let (om, os) = (0.5 * (l + r), 0.5 * (l - r));
            sum_m2 += f64::from(om * om);
            sum_s2 += f64::from(os * os);
            for p in &mut self.lfo_phase {
                *p += f64::from(lfo_inc);
                if *p >= 1.0 {
                    *p -= 1.0;
                }
            }
        }
        let total = sum_m2 + sum_s2;
        let ratio = if total > 1.0e-9 {
            (sum_s2 / total) as f32
        } else {
            0.0
        };
        let now = 1.0 - 2.0 * ratio.clamp(0.0, 1.0);
        self.correlation = self.correlation * 0.8 + now * 0.2;
        block.set_meter(CORRELATION_SLOT, self.correlation);
    }
}
