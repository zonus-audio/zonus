//! The doubler (C++ `DoublerDevice`): up to three clones of the input, each a short delay (11 to
//! 38 ms) that wanders around its own base by a range TIGHTNESS sets, gliding to a new target every
//! 140 to 520 ms with its own small level difference, slowly detuned (a delay that moves is a pitch
//! that moves), damped, and placed in the field; an onset (a fast envelope over a slow one) makes
//! every clone pick somewhere new and hold still for 45 ms, so the attacks stay together (LOCK).
//!
//! The wandering is random, seeded from the clock: two instances never
//! play alike, so the null test records its number and the port is held by measurement.
//! The generator is a 48-bit linear congruential one
//! (the published `java.util.Random` algorithm), the line our own `FractionalDelayLine`.

use zonus_device_sdk::{Block, DeviceDef, ParamSpec, Processor};
use zonus_dsp::Lcg48;
use zonus_dsp::contract::mul_add as fma;
use zonus_dsp::delay_line::FractionalDelayLine;

use crate::db::db_to_gain;
use crate::eq::{Pass, Tdf2, pass};

pub mod editor;

pub const MAX_VOICES: usize = 3;
pub const MIN_DELAY_MS: f32 = 11.0;
pub const MAX_DELAY_MS: f32 = 38.0;
const BASE_MS: [f32; MAX_VOICES] = [16.0, 24.5, 31.0];
const MAX_DRIFT_MS: f32 = 7.0;
const MIN_DRIFT_MS: f32 = 0.35;
const GLIDE_MS: f32 = 90.0;
const RETARGET_MIN_MS: f32 = 140.0;
const RETARGET_MAX_MS: f32 = 520.0;
const DETUNE_ROAM_MS: f32 = 4.0;
const LOCK_MS: f32 = 45.0;
const ONSET_HOLDOFF_MS: f32 = 60.0;
const DAMP_MIN_HZ: f32 = 2200.0;
const DAMP_MAX_HZ: f32 = 19_000.0;

pub const DUBS_NAMES: [&str; 3] = ["1", "2", "3"];

pub const DUBS: usize = 0;
pub const TIGHTNESS: usize = 1;
pub const EFFECT: usize = 2;
pub const DRY: usize = 3;
pub const LOCK: usize = 4;
pub const DAMP: usize = 5;
pub const DETUNE: usize = 6;
pub const fn pan(v: usize) -> usize {
    7 + v
}
pub const DRY_PAN: usize = 10;
pub const DRY_MUTE: usize = 11;

/// The metering slots: each clone's delay now (ms), and whether an onset holds them (1).
pub const DELAY_SLOT: usize = 0;
pub const LOCKED_SLOT: usize = MAX_VOICES;

static PARAMS: [ParamSpec; 12] = [
    ParamSpec::choice("dubs", "Dubs", &DUBS_NAMES, 1),
    ParamSpec::float("tightness", "Tightness", 0.0, 1.0, 0.6).with_step(0.001),
    ParamSpec::float("effect", "Effect", 0.0, 1.0, 0.55).with_step(0.001),
    ParamSpec::float("dry", "Dry", 0.0, 1.0, 1.0).with_step(0.001),
    ParamSpec::bool("lock", "Transient Lock", true),
    ParamSpec::float("damp", "Damp", 0.0, 1.0, 0.25).with_step(0.001),
    ParamSpec::float("detune", "Detune", 0.0, 25.0, 7.0)
        .with_step(0.1)
        .with_unit("ct"),
    ParamSpec::float("pan1", "Clone 1 Pan", -1.0, 1.0, 1.0).with_step(0.01),
    ParamSpec::float("pan2", "Clone 2 Pan", -1.0, 1.0, -1.0).with_step(0.01),
    ParamSpec::float("pan3", "Clone 3 Pan", -1.0, 1.0, 0.45).with_step(0.01),
    ParamSpec::float("drypan", "Dry Pan", -1.0, 1.0, 0.0).with_step(0.01),
    ParamSpec::bool("drymute", "Mute Dry", false),
];

pub static DEF: DeviceDef = DeviceDef {
    id: "doubler",
    name: "Doubler",
    category: "Time",
    features: &["audio-effect", "delay", "stereo"],
    params: &PARAMS,
    presets: Some(include_str!("../../../../resources/presets/doubler.json")),
    create: || Box::new(Doubler::default()),
    editor: Some(&editor::EDITOR),
    meter_slots: MAX_VOICES + 1,
    ..DeviceDef::DEFAULTS
};

pub fn active_voices(p: &[f64]) -> usize {
    ((p[DUBS] as f32 as i32) + 1).clamp(1, MAX_VOICES as i32) as usize
}

/// How far a clone wanders either side of its base, ms.
pub fn drift_range_ms(p: &[f64]) -> f32 {
    let tight = (p[TIGHTNESS] as f32).clamp(0.0, 1.0);
    fma(1.0 - tight, MAX_DRIFT_MS - MIN_DRIFT_MS, MIN_DRIFT_MS)
}

/// Constant-power placement, -1 hard left to +1 hard right.
pub fn pan_gains(pan: f32) -> (f32, f32) {
    let angle = fma(pan.clamp(-1.0, 1.0), 0.5, 0.5) * std::f32::consts::FRAC_PI_2;
    (angle.cos(), angle.sin())
}

#[derive(Clone, Copy, Debug)]
struct Voice {
    base_ms: f32,
    current_ms: f32,
    target_ms: f32,
    gain: f32,
    until_retarget: i32,
    detune_dir: f32,
    detune_offset_ms: f32,
}

pub struct Doubler {
    sr: f64,
    channels: usize,
    voices: [Voice; MAX_VOICES],
    line: FractionalDelayLine,
    damping: [Tdf2; MAX_VOICES],
    rng: Lcg48,
    fast_env: f32,
    slow_env: f32,
    lock_countdown: i32,
    since_onset: i32,
}

impl Default for Doubler {
    fn default() -> Self {
        Self {
            sr: 0.0,
            channels: 2,
            voices: std::array::from_fn(|v| Voice {
                base_ms: BASE_MS[v],
                current_ms: BASE_MS[v],
                target_ms: BASE_MS[v],
                gain: 1.0,
                until_retarget: 0,
                detune_dir: 1.0,
                detune_offset_ms: 0.0,
            }),
            line: FractionalDelayLine::default(),
            damping: Default::default(),
            rng: Lcg48::seeded_by_clock(),
            fast_env: 0.0,
            slow_env: 0.0,
            lock_countdown: 0,
            since_onset: 0,
        }
    }
}

impl Doubler {
    fn pick(&mut self, v: usize, range: f32) {
        let r = self.rng.next_float();
        let target = fma(fma(r, 2.0, -1.0), range, self.voices[v].base_ms);
        self.voices[v].target_ms = target.clamp(MIN_DELAY_MS, MAX_DELAY_MS);
        let g = self.rng.next_float();
        self.voices[v].gain = db_to_gain(fma(g, 2.0, -1.0) * 1.5);
        let t = self.rng.next_float();
        let ms = fma(t, RETARGET_MAX_MS - RETARGET_MIN_MS, RETARGET_MIN_MS);
        self.voices[v].until_retarget = (f64::from(ms) * 0.001 * self.sr.max(1.0)) as i32;
        self.voices[v].detune_dir = if self.rng.next_bool() { 1.0 } else { -1.0 };
    }

    fn pick_all(&mut self, range: f32) {
        for v in 0..MAX_VOICES {
            self.pick(v, range);
        }
    }
}

impl Processor for Doubler {
    fn configure(&mut self, main_channels: usize) {
        self.channels = main_channels.clamp(1, 2);
    }

    fn activate(&mut self, sample_rate: f64, _: u32) {
        self.sr = sample_rate;
        self.line.prepare(
            self.channels,
            (f64::from(MAX_DELAY_MS) * 0.001 * sample_rate).ceil() as usize + 8,
        );
        self.damping = Default::default();
        self.fast_env = 0.0;
        self.slow_env = 0.0;
        self.lock_countdown = 0;
        self.since_onset = 0;
    }

    fn prime(&mut self, p: &[f64]) {
        self.pick_all(drift_range_ms(p));
        for v in &mut self.voices {
            v.current_ms = v.target_ms;
            v.detune_offset_ms = 0.0;
        }
    }

    fn process(&mut self, block: &mut Block, p: &[f64]) {
        let chans = block.channels().min(self.channels);
        let n = block.frames();
        if self.sr <= 0.0 || chans == 0 || n == 0 {
            return;
        }
        let at = |k: usize| p[k] as f32;
        let count = active_voices(p);
        let wet = at(EFFECT);
        let dry = at(DRY) * if at(DRY_MUTE) >= 0.5 { 0.0 } else { 1.0 };
        let locking = at(LOCK) > 0.5;
        let damp = at(DAMP).clamp(0.0, 1.0);
        let range = drift_range_ms(p);
        for v in 0..MAX_VOICES {
            let t = damp * fma(0.2, v as f32, 0.6);
            let hz = fma(t, DAMP_MIN_HZ - DAMP_MAX_HZ, DAMP_MAX_HZ).clamp(DAMP_MIN_HZ, DAMP_MAX_HZ);
            self.damping[v].c = pass(Pass::Low, self.sr, hz, std::f32::consts::FRAC_1_SQRT_2);
        }
        let cents = at(DETUNE).max(0.0);
        let detune_step = ((2.0f32.powf(cents / 1200.0) - 1.0) * 1000.0) / self.sr as f32;
        let to_samples = (self.sr * 0.001) as f32;
        let lock_samples = (f64::from(LOCK_MS) * 0.001 * self.sr) as i32;
        let holdoff = (f64::from(ONSET_HOLDOFF_MS) * 0.001 * self.sr) as i32;
        let fast_coef = (-1.0f32 / (0.002 * self.sr) as f32).exp();
        let slow_coef = (-1.0f32 / (0.120 * self.sr) as f32).exp();
        let glide = (f64::from(GLIDE_MS) * 0.001 * self.sr) as f32;
        let step = if glide > 1.0 { 1.0 / glide } else { 1.0 };
        let dp = at(DRY_PAN).clamp(-1.0, 1.0);
        let mut dry_in = [0.0f32; 2];
        for i in 0..n {
            let mut mono = 0.0f32;
            for ch in 0..chans {
                dry_in[ch] = block.channel_mut(ch)[i];
                mono += dry_in[ch];
            }
            mono /= chans as f32;
            for ch in 0..chans {
                self.line.write(ch, dry_in[ch]);
            }
            let rect = mono.abs();
            self.fast_env = if rect > self.fast_env {
                rect
            } else {
                fma(self.fast_env, fast_coef, rect * (1.0 - fast_coef))
            };
            self.slow_env = fma(self.slow_env, slow_coef, rect * (1.0 - slow_coef));
            self.since_onset += 1;
            if locking
                && self.since_onset > holdoff
                && self.fast_env > fma(self.slow_env, 2.0, 0.002)
            {
                self.pick_all(range);
                self.lock_countdown = lock_samples;
                self.since_onset = 0;
            }
            for v in 0..count {
                self.voices[v].until_retarget -= 1;
                if self.voices[v].until_retarget <= 0 {
                    self.pick(v, range);
                }
            }
            if self.lock_countdown > 0 {
                self.lock_countdown -= 1;
            } else {
                for voice in &mut self.voices {
                    voice.current_ms = fma(
                        voice.target_ms - voice.current_ms,
                        step.clamp(0.0, 1.0),
                        voice.current_ms,
                    );
                }
                if detune_step > 0.0 {
                    for voice in &mut self.voices[..count] {
                        voice.detune_offset_ms =
                            fma(voice.detune_dir, detune_step, voice.detune_offset_ms);
                        if voice.detune_offset_ms <= -DETUNE_ROAM_MS {
                            voice.detune_offset_ms = -DETUNE_ROAM_MS;
                            voice.detune_dir = 1.0;
                        }
                        if voice.detune_offset_ms >= DETUNE_ROAM_MS {
                            voice.detune_offset_ms = DETUNE_ROAM_MS;
                            voice.detune_dir = -1.0;
                        }
                    }
                }
            }
            let mut wet_out = [0.0f32; 2];
            for v in 0..count {
                let voice = self.voices[v];
                let d = (voice.current_ms + voice.detune_offset_ms)
                    .clamp(MIN_DELAY_MS, MAX_DELAY_MS)
                    * to_samples;
                let mut sample = 0.0f32;
                for ch in 0..chans {
                    sample += self.line.read(ch, d);
                }
                let s = self.damping[v].process(sample / chans as f32) * voice.gain;
                if chans < 2 {
                    wet_out[0] += s;
                } else {
                    let (lg, rg) = pan_gains(at(pan(v)));
                    wet_out[0] = fma(s, lg, wet_out[0]);
                    wet_out[1] = fma(s, rg, wet_out[1]);
                }
            }
            for ch in 0..chans {
                let mut g = dry;
                if chans >= 2 && dp.abs() > 1.0e-4 {
                    let (lg, rg) = pan_gains(dp);
                    g *= (if ch == 0 { lg } else { rg }) * std::f32::consts::SQRT_2;
                }
                block.channel_mut(ch)[i] = fma(dry_in[ch], g, wet_out[ch] * wet);
            }
        }
        for v in 0..MAX_VOICES {
            let d = (self.voices[v].current_ms + self.voices[v].detune_offset_ms)
                .clamp(MIN_DELAY_MS, MAX_DELAY_MS);
            block.set_meter(DELAY_SLOT + v, d);
        }
        block.set_meter(LOCKED_SLOT, if self.lock_countdown > 0 { 1.0 } else { 0.0 });
    }
}
