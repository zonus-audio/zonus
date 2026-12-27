//! The vocoder (C++ `VocoderDevice`): the sidechain is the modulator (the voice), the track the
//! carrier. Its spectrum is split into log-spaced bands; each band's envelope opens the same band of
//! the carrier, shifted by SHIFT semitones. The consonants, above where the bands reach, pass
//! through a gentle high pass, or the words stop being words. TILT slopes the bands, WIDTH spreads
//! them across the field (alternating, so neighbours do not stack on one side), FREEZE holds the
//! envelopes where they are.
//!
//! Class A: the C++
//! arithmetic in its types, multiply-adds fused where clang fuses them.

use zonus_device_sdk::{Block, DeviceDef, ParamSpec, Processor};
use zonus_dsp::contract::mul_add as fma;

use crate::bandpass::BandpassSvf;
use crate::crossover::pan_gains;
use crate::db::db_to_gain;
use crate::eq::bandwidth_octaves_to_q;

pub mod editor;

pub const MAX_BANDS: usize = 24;
/// The band counts on offer, append-only (a preset stores the index).
pub const BAND_COUNTS: [usize; 5] = [8, 12, 16, 20, 24];
pub const BAND_NAMES: [&str; 5] = ["8 bands", "12 bands", "16 bands", "20 bands", "24 bands"];
pub const CHANNELS: [&str; 3] = ["Mono", "Left", "Right"];

pub const BANDS: usize = 0;
pub const ANALYSIS: usize = 1;
pub const MIN_HZ: usize = 2;
pub const MAX_HZ: usize = 3;
pub const RESO: usize = 4;
pub const SHIFT: usize = 5;
pub const ATTACK: usize = 6;
pub const DECAY: usize = 7;
pub const FREEZE: usize = 8;
pub const HP_MIX: usize = 9;
pub const TILT: usize = 10;
pub const WIDTH: usize = 11;
pub const MIX: usize = 12;
pub const OUTPUT: usize = 13;
pub const DRY_MUTE: usize = 14;

/// The metering slots: each band's envelope (0..1, 0 past the band count), then whether a
/// modulator is arriving (1 or 0, held a second), then the modulator's level (a peak envelope).
pub const BAND_SLOT: usize = 0;
pub const PRESENT_SLOT: usize = MAX_BANDS;
pub const LEVEL_SLOT: usize = MAX_BANDS + 1;

static PARAMS: [ParamSpec; 15] = [
    ParamSpec::choice("bands", "Bands", &BAND_NAMES, 2),
    ParamSpec::choice("anch", "Analysis Channel", &CHANNELS, 0),
    ParamSpec::float("minhz", "Min Frequency", 50.0, 800.0, 120.0)
        .with_step(1.0)
        .with_skew(0.4)
        .with_unit("Hz"),
    ParamSpec::float("maxhz", "Max Frequency", 1500.0, 16_000.0, 8000.0)
        .with_step(1.0)
        .with_skew(0.4)
        .with_unit("Hz"),
    ParamSpec::float("reso", "Resonance", 0.0, 1.0, 0.5).with_step(0.001),
    ParamSpec::float("shift", "Shift", -24.0, 24.0, 0.0)
        .with_step(0.01)
        .with_unit("st"),
    ParamSpec::float("attack", "Attack", 0.1, 100.0, 3.0)
        .with_step(0.01)
        .with_skew(0.4)
        .with_unit("ms"),
    ParamSpec::float("decay", "Decay", 5.0, 500.0, 40.0)
        .with_step(0.1)
        .with_skew(0.4)
        .with_unit("ms"),
    ParamSpec::bool("freeze", "Freeze", false),
    ParamSpec::float("hpmix", "HP Mix", 0.0, 1.0, 0.15).with_step(0.001),
    ParamSpec::float("tilt", "Tilt", -1.0, 1.0, 0.0).with_step(0.001),
    ParamSpec::float("width", "Width", 0.0, 1.0, 0.0).with_step(0.001),
    ParamSpec::float("mix", "Mix", 0.0, 1.0, 1.0).with_step(0.001),
    ParamSpec::float("output", "Output", -24.0, 24.0, 6.0)
        .with_step(0.1)
        .with_unit("dB"),
    ParamSpec::bool("drymute", "Mute Dry", false),
];

pub static DEF: DeviceDef = DeviceDef {
    id: "vocoder",
    name: "Vocoder",
    category: "EQ",
    features: &["audio-effect", "phase-vocoder", "stereo"],
    params: &PARAMS,
    presets: Some(include_str!("../../../../resources/presets/vocoder.json")),
    create: || Box::new(Vocoder::default()),
    editor: Some(&editor::EDITOR),
    // The C++ port is "Sidechain"; "Modulator (the voice)" is what the app calls the feed.
    sidechains: &["Sidechain"],
    // The sidechain is the whole device.
    sidechain_in_use: Some(|_, input| input == 0),
    meter_slots: MAX_BANDS + 2,
    ..DeviceDef::DEFAULTS
};

/// How many bands the parameter chooses.
pub fn band_count(p: &[f64]) -> usize {
    BAND_COUNTS[(p[BANDS] as f32 as i32).clamp(0, 4) as usize]
}

fn edges(p: &[f64]) -> (f32, f32) {
    let lo = (p[MIN_HZ] as f32).clamp(20.0, 1000.0);
    let hi = (lo * 2.0).max(p[MAX_HZ] as f32);
    (lo, hi)
}

/// Where band `index` listens, Hz: log-spaced between MIN and MAX.
pub fn analysis_hz(p: &[f64], index: usize) -> f32 {
    let n = band_count(p);
    let (lo, hi) = edges(p);
    let t = if n > 1 {
        index.min(n - 1) as f32 / (n - 1) as f32
    } else {
        0.0
    };
    lo * (hi / lo).powf(t)
}

/// ...and where it plays: the same, shifted by SHIFT.
pub fn carrier_hz(p: &[f64], index: usize) -> f32 {
    (analysis_hz(p, index) * 2.0f32.powf(p[SHIFT] as f32 / 12.0)).clamp(20.0, 20_000.0)
}

/// The Q every band runs at: the spacing's own bandwidth (bands that meet at their half-power
/// points), scaled by RESONANCE.
pub fn band_q(p: &[f64]) -> f32 {
    let n = band_count(p);
    let (lo, hi) = edges(p);
    let octaves = (hi / lo).log2() / (n.max(2) - 1) as f32;
    let base = bandwidth_octaves_to_q(octaves.max(0.05));
    let scale = fma((p[RESO] as f32).clamp(0.0, 1.0), 3.0 - 0.5, 0.5);
    (base * scale).clamp(0.3, 40.0)
}

/// A one-pole follower with its own attack and decay, one per band.
#[derive(Clone, Copy, Debug)]
struct BandEnvelope {
    value: f32,
    attack: f32,
    decay: f32,
}

impl Default for BandEnvelope {
    fn default() -> Self {
        Self {
            value: 0.0,
            attack: 0.1,
            decay: 0.01,
        }
    }
}

impl BandEnvelope {
    fn coef(ms: f32, sr: f64) -> f32 {
        (1.0 - (-1.0 / (f64::from(ms) * 0.001 * sr).max(1.0)).exp()) as f32
    }

    fn set_times(&mut self, attack_ms: f32, decay_ms: f32, sr: f64) {
        self.attack = Self::coef(attack_ms, sr);
        self.decay = Self::coef(decay_ms, sr);
    }

    fn process(&mut self, rectified: f32) -> f32 {
        let c = if rectified > self.value {
            self.attack
        } else {
            self.decay
        };
        self.value = fma(rectified - self.value, c, self.value);
        self.value
    }
}

/// A gentle one-pole high pass for the consonants.
#[derive(Clone, Copy, Debug)]
struct OnePoleHighPass {
    coef: f32,
    state: f32,
}

impl Default for OnePoleHighPass {
    fn default() -> Self {
        Self {
            coef: 0.5,
            state: 0.0,
        }
    }
}

impl OnePoleHighPass {
    fn set(&mut self, hz: f32, sr: f64) {
        let hz = f64::from(hz).clamp(20.0, sr * 0.45);
        self.coef = (1.0 - (-std::f64::consts::TAU * hz / sr).exp()) as f32;
    }

    fn process(&mut self, x: f32) -> f32 {
        self.state = fma(self.coef, x - self.state, self.state);
        x - self.state
    }
}

pub struct Vocoder {
    sr: f64,
    analysis: [BandpassSvf; MAX_BANDS],
    carrier: [[BandpassSvf; MAX_BANDS]; 2],
    envelopes: [BandEnvelope; MAX_BANDS],
    gain_l: [f32; MAX_BANDS],
    gain_r: [f32; MAX_BANDS],
    consonants: [OnePoleHighPass; 2],
    mix_now: f32,
    trim_now: f32,
    mod_env: f32,
    mod_level: f32,
}

impl Default for Vocoder {
    fn default() -> Self {
        Self {
            sr: 48_000.0,
            analysis: [BandpassSvf::default(); MAX_BANDS],
            carrier: [[BandpassSvf::default(); MAX_BANDS]; 2],
            envelopes: [BandEnvelope::default(); MAX_BANDS],
            gain_l: [0.0; MAX_BANDS],
            gain_r: [0.0; MAX_BANDS],
            consonants: [OnePoleHighPass::default(); 2],
            mix_now: 1.0,
            trim_now: 1.0,
            mod_env: 0.0,
            mod_level: 0.0,
        }
    }
}

impl Processor for Vocoder {
    fn activate(&mut self, sample_rate: f64, _: u32) {
        *self = Self::default();
        self.sr = if sample_rate > 0.0 {
            sample_rate
        } else {
            48_000.0
        };
    }

    fn prime(&mut self, p: &[f64]) {
        self.mix_now = (p[MIX] as f32).clamp(0.0, 1.0);
        self.trim_now = db_to_gain(p[OUTPUT] as f32);
    }

    fn process(&mut self, block: &mut Block, p: &[f64]) {
        let chans = block.channels().min(2);
        let n = block.frames();
        if chans == 0 || n == 0 {
            return;
        }
        let count = band_count(p);
        let q = f64::from(band_q(p));
        let frozen = p[FREEZE] as f32 > 0.5;
        let hp = (p[HP_MIX] as f32).clamp(0.0, 1.0);
        let slope = (p[TILT] as f32).clamp(-1.0, 1.0);
        let spread = (p[WIDTH] as f32).clamp(0.0, 1.0);
        let channel = (p[ANALYSIS] as f32 as i32).clamp(0, 2);
        let (attack, decay) = (p[ATTACK] as f32, p[DECAY] as f32);
        for b in 0..count {
            self.analysis[b].set(f64::from(analysis_hz(p, b)), q, self.sr);
            let c = f64::from(carrier_hz(p, b));
            for side in &mut self.carrier {
                side[b].set(c, q, self.sr);
            }
            self.envelopes[b].set_times(attack, decay, self.sr);
            // TILT: a straight slope in dB across the bands, +-12 dB end to end.
            let t = if count > 1 {
                b as f32 / (count - 1) as f32 - 0.5
            } else {
                0.0
            };
            let g = db_to_gain(slope * t * 24.0);
            // WIDTH: alternating across the field.
            let pos = if count > 1 {
                let k = if b % 2 == 0 { b / 2 } else { count - 1 - b / 2 };
                2.0 * k as f32 / (count - 1) as f32 - 1.0
            } else {
                0.0
            };
            let (l, r) = pan_gains(pos * spread);
            self.gain_l[b] = g * l * std::f32::consts::SQRT_2;
            self.gain_r[b] = g * r * std::f32::consts::SQRT_2;
        }
        // The consonants sit above the top band, where s, t and f live.
        let hp_hz = analysis_hz(p, count - 1).clamp(1000.0, (self.sr * 0.45) as f32);
        for c in &mut self.consonants {
            c.set(hp_hz, self.sr);
        }
        let wet_target = (p[MIX] as f32).clamp(0.0, 1.0);
        let trim_target = db_to_gain(p[OUTPUT] as f32);
        let smooth = (1.0 - (-1.0 / (0.020 * self.sr)).exp()) as f32;
        let dry_gain = if p[DRY_MUTE] as f32 >= 0.5 { 0.0 } else { 1.0 };
        let mut mod_peak = 0.0f32;
        for i in 0..n {
            // The modulator: a stereo sidechain, a port nothing feeds reading as silence.
            let side = |c: usize| block.sidechain(0, c).map_or(0.0, |s| s[i]);
            let modulator = match channel {
                1 => side(0),
                2 => side(1),
                _ => (side(0) + side(1)) / 2.0,
            };
            mod_peak = mod_peak.max(modulator.abs());
            let in_l = block.channel_mut(0)[i];
            let in_r = if chans > 1 {
                block.channel_mut(1)[i]
            } else {
                in_l
            };
            let (mut wet_l, mut wet_r) = (0.0f32, 0.0f32);
            for b in 0..count {
                let band = self.analysis[b].process(modulator);
                let env = if frozen {
                    self.envelopes[b].value
                } else {
                    self.envelopes[b].process(band.abs())
                };
                wet_l = fma(
                    self.carrier[0][b].process(in_l) * env,
                    self.gain_l[b],
                    wet_l,
                );
                wet_r = fma(
                    self.carrier[1][b].process(in_r) * env,
                    self.gain_r[b],
                    wet_r,
                );
            }
            if hp > 0.0 {
                wet_l = fma(self.consonants[0].process(modulator), hp, wet_l);
                wet_r = fma(self.consonants[1].process(modulator), hp, wet_r);
            }
            self.mix_now = fma(wet_target - self.mix_now, smooth, self.mix_now);
            self.trim_now = fma(trim_target - self.trim_now, smooth, self.trim_now);
            let wet = self.mix_now;
            let dry = (1.0 - wet) * dry_gain;
            block.channel_mut(0)[i] = fma(in_l, dry, wet_l * wet) * self.trim_now;
            if chans > 1 {
                block.channel_mut(1)[i] = fma(in_r, dry, wet_r * wet) * self.trim_now;
            }
        }
        for b in 0..MAX_BANDS {
            let v = if b < count {
                self.envelopes[b].value
            } else {
                0.0
            };
            block.set_meter(BAND_SLOT + b, v);
        }
        // Held a second after the last sound: a gap between words is silence too.
        let release = (-(n as f64) / self.sr).exp() as f32;
        self.mod_env = mod_peak.max(self.mod_env * release);
        block.set_meter(PRESENT_SLOT, if self.mod_env > 0.0005 { 1.0 } else { 0.0 });
        let meter_release = (-(n as f64) / (0.15 * self.sr)).exp() as f32;
        self.mod_level = mod_peak.max(self.mod_level * meter_release);
        block.set_meter(LEVEL_SLOT, self.mod_level);
    }
}
