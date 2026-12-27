//! The plex delay (C++ `PlexDelayDevice`): up to eight delay lines at mutually incommensurate
//! lengths around a base time (SIZE spreads them), cross-fed by three passes of plane rotations
//! (DIFFUSION is the angle, so 0 is separate echoes and 1 a wash), each line damped by a one-pole
//! low and high cut and decaying to -60 dB in DECAY seconds, its read wobbled by an LFO, optionally
//! pitch-shifted in the loop (SHIFT per trip, DETUNE spread across the lines) by the shimmer's grain
//! shifter. HOLD freezes what is in the matrix. A pre-delay feeds it; the lines alternate sign on
//! the way in and are spread across the field on the way out.
//!
//! Class A: our own DSP; multiply-adds
//! fused where clang fuses the C++.

use zonus_device_sdk::{Block, DeviceDef, ParamSpec, Processor};
use zonus_dsp::contract::mul_add as fma;
use zonus_dsp::delay_line::FractionalDelayLine;
use zonus_fx::shimmer::PitchShifter;

use crate::db::db_to_gain;
use crate::delay::{DIVISIONS, MODIFIERS, division_beats};

pub mod editor;

pub const MAX_LINES: usize = 8;
pub const MAX_BASE_MS: f32 = 1500.0;
pub const MAX_LINE_SECONDS: f32 = 3.5;
pub const MAX_GRAIN_MS: f32 = 200.0;
const LOW_CUT_OFF_HZ: f32 = 20.0;
const HIGH_CUT_OFF_HZ: f32 = 19_500.0;
const RATIOS: [f32; MAX_LINES] = [0.53, 0.67, 0.81, 0.94, 1.09, 1.27, 1.48, 1.71];
const MIN_SPREAD: f32 = 0.12;

pub const LINE_NAMES: [&str; 7] = [
    "2 lines", "3 lines", "4 lines", "5 lines", "6 lines", "7 lines", "8 lines",
];

pub const LINES: usize = 0;
pub const SYNC: usize = 1;
pub const TIME: usize = 2;
pub const DIV: usize = 3;
pub const DMOD: usize = 4;
pub const SIZE: usize = 5;
pub const DECAY: usize = 6;
pub const DIFF: usize = 7;
pub const PREDELAY: usize = 8;
pub const LOW_CUT: usize = 9;
pub const HIGH_CUT: usize = 10;
pub const MOD_RATE: usize = 11;
pub const MOD_DEPTH: usize = 12;
pub const WIDTH: usize = 13;
pub const HOLD: usize = 14;
pub const SHIFT: usize = 15;
pub const DETUNE: usize = 16;
pub const GRAIN: usize = 17;
pub const MIX: usize = 18;
pub const OUTPUT: usize = 19;
pub const DRY_MUTE: usize = 20;

/// The metering slots: the input's and the tail's level (peak and fall), the base time now (ms),
/// whether the host's tempo is known.
pub const INPUT_SLOT: usize = 0;
pub const TAIL_SLOT: usize = 1;
pub const MS_SLOT: usize = 2;
pub const KNOWN_SLOT: usize = 3;

static PARAMS: [ParamSpec; 21] = [
    ParamSpec::choice("lines", "Delay Lines", &LINE_NAMES, 6),
    ParamSpec::bool("sync", "Tempo Sync", false),
    ParamSpec::float("time", "Base Time", 20.0, MAX_BASE_MS as f64, 400.0)
        .with_step(0.1)
        .with_skew(0.4)
        .with_unit("ms"),
    ParamSpec::choice("div", "Division", &DIVISIONS, 2),
    ParamSpec::choice("dmod", "Division Mod", &MODIFIERS, 0),
    ParamSpec::float("size", "Size", 0.0, 1.0, 0.5).with_step(0.001),
    ParamSpec::float("decay", "Decay Time", 0.1, 30.0, 3.0)
        .with_step(0.01)
        .with_skew(0.4)
        .with_unit("s"),
    ParamSpec::float("diff", "Diffusion", 0.0, 1.0, 0.8).with_step(0.001),
    ParamSpec::float("predelay", "Pre-Delay", 0.0, 500.0, 0.0)
        .with_step(0.1)
        .with_skew(0.5)
        .with_unit("ms"),
    ParamSpec::float("lowcut", "Low Cut", 20.0, 2000.0, 20.0)
        .with_step(1.0)
        .with_skew(0.35)
        .with_unit("Hz"),
    ParamSpec::float("highcut", "High Cut", 200.0, 20_000.0, 8000.0)
        .with_step(1.0)
        .with_skew(0.35)
        .with_unit("Hz"),
    ParamSpec::float("modrate", "Mod Rate", 0.02, 5.0, 0.4)
        .with_step(0.001)
        .with_skew(0.5)
        .with_unit("Hz"),
    ParamSpec::float("moddepth", "Mod Depth", 0.0, 1.0, 0.3).with_step(0.001),
    ParamSpec::float("width", "Width", 0.0, 1.0, 1.0).with_step(0.001),
    ParamSpec::bool("hold", "Hold", false),
    ParamSpec::float("shift", "Shift", -24.0, 24.0, 0.0)
        .with_step(0.01)
        .with_unit("st"),
    ParamSpec::float("detune", "Detune", 0.0, 50.0, 0.0)
        .with_step(0.1)
        .with_unit("ct"),
    ParamSpec::float("grain", "Granule", 20.0, MAX_GRAIN_MS as f64, 80.0)
        .with_step(1.0)
        .with_unit("ms"),
    ParamSpec::float("mix", "Mix", 0.0, 1.0, 0.35).with_step(0.001),
    ParamSpec::float("output", "Output", -24.0, 12.0, 0.0)
        .with_step(0.1)
        .with_unit("dB"),
    ParamSpec::bool("drymute", "Mute Dry", false),
];

pub static DEF: DeviceDef = DeviceDef {
    id: "plexdelay",
    name: "Plex Delay",
    category: "Time",
    features: &["audio-effect", "delay", "stereo"],
    params: &PARAMS,
    presets: Some(include_str!("../../../../resources/presets/plexdelay.json")),
    create: || Box::new(PlexDelay::default()),
    editor: Some(&editor::EDITOR),
    tail: Some(|p| (f64::from((p[DECAY] as f32).max(0.05)) + p[PREDELAY] * 0.001).min(30.0)),
    meter_slots: 4,
    ..DeviceDef::DEFAULTS
};

/// What the network runs on.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Settings {
    pub lines: usize,
    pub base_ms: f32,
    pub size: f32,
    pub decay_sec: f32,
    pub diffusion: f32,
    pub low_cut_hz: f32,
    pub high_cut_hz: f32,
    pub mod_rate_hz: f32,
    pub mod_depth: f32,
    pub width: f32,
    pub hold: bool,
    pub shift_semis: f32,
    pub detune_cents: f32,
    pub grain_ms: f32,
}

impl Settings {
    /// Whether a shifter would do anything (at zero and zero they are skipped, not run at 1).
    pub fn pitch_active(&self) -> bool {
        self.shift_semis.abs() > 0.005 || self.detune_cents > 0.05
    }

    /// The settings the parameters make, with the base time `base_ms` resolved.
    pub fn of(p: &[f64], base_ms: f32) -> Self {
        let at = |k: usize| p[k] as f32;
        Settings {
            lines: ((2 + at(LINES) as i32) as usize).clamp(2, MAX_LINES),
            base_ms: base_ms.clamp(5.0, MAX_BASE_MS),
            size: at(SIZE).clamp(0.0, 1.0),
            decay_sec: at(DECAY).max(0.05),
            diffusion: at(DIFF).clamp(0.0, 1.0),
            low_cut_hz: at(LOW_CUT),
            high_cut_hz: at(HIGH_CUT),
            mod_rate_hz: at(MOD_RATE),
            mod_depth: at(MOD_DEPTH).clamp(0.0, 1.0),
            width: at(WIDTH).clamp(0.0, 1.0),
            hold: at(HOLD) > 0.5,
            shift_semis: at(SHIFT).clamp(-24.0, 24.0),
            detune_cents: at(DETUNE).clamp(0.0, 50.0),
            grain_ms: at(GRAIN).clamp(20.0, MAX_GRAIN_MS),
        }
    }
}

/// The base time the parameters ask for, ms (the note value at `bpm` while synced).
pub fn base_ms(p: &[f64], bpm: f64) -> f32 {
    if p[SYNC] as f32 > 0.5 {
        (division_beats(p[DIV], p[DMOD]) * 60_000.0 / bpm.max(1.0)) as f32
    } else {
        p[TIME] as f32
    }
}

fn ratio_for(size: f32, index: usize) -> f32 {
    let centred = RATIOS[index.min(MAX_LINES - 1)] - 1.0;
    fma(
        centred,
        fma(1.0 - MIN_SPREAD, size.clamp(0.0, 1.0), MIN_SPREAD),
        1.0,
    )
}

/// Line `index`'s length, ms.
pub fn line_length_ms(s: &Settings, index: usize) -> f32 {
    (s.base_ms.clamp(5.0, MAX_BASE_MS) * ratio_for(s.size, index))
        .clamp(1.0, MAX_LINE_SECONDS * 1000.0)
}

/// A one-pole low and high cut in a line's feedback.
#[derive(Clone, Copy, Debug)]
struct LoopFilter {
    hp_coef: f32,
    lp_coef: f32,
    hp: f32,
    lp: f32,
    hp_on: bool,
    lp_on: bool,
}

impl Default for LoopFilter {
    fn default() -> Self {
        Self {
            hp_coef: 0.0,
            lp_coef: 1.0,
            hp: 0.0,
            lp: 0.0,
            hp_on: false,
            lp_on: false,
        }
    }
}

impl LoopFilter {
    fn set(&mut self, low: f32, high: f32, sr: f64) {
        self.hp_on = low > LOW_CUT_OFF_HZ;
        self.lp_on = high < HIGH_CUT_OFF_HZ;
        let coef = |hz: f32| (1.0 - (-std::f64::consts::TAU * f64::from(hz) / sr).exp()) as f32;
        self.hp_coef = if self.hp_on { coef(low) } else { 0.0 };
        self.lp_coef = if self.lp_on { coef(high) } else { 1.0 };
    }

    fn process(&mut self, mut x: f32) -> f32 {
        if self.hp_on {
            self.hp = fma(self.hp_coef, x - self.hp, self.hp);
            x -= self.hp;
        }
        if self.lp_on {
            self.lp = fma(self.lp_coef, x - self.lp, self.lp);
            x = self.lp;
        }
        x
    }

    fn reset(&mut self) {
        self.hp = 0.0;
        self.lp = 0.0;
    }
}

/// The network: the device's, and the editor's preview of the echo pattern.
#[derive(Default)]
pub struct Network {
    pub sr: f64,
    max_samples: usize,
    lines: Vec<FractionalDelayLine>,
    filters: [LoopFilter; MAX_LINES],
    shifters: Vec<PitchShifter>,
    target: [f32; MAX_LINES],
    wanted: [f32; MAX_LINES],
    gain: [f32; MAX_LINES],
    phase: [f32; MAX_LINES],
    set: Option<Settings>,
    n: usize,
    lfo_inc: f32,
    mod_samples: f32,
    cos_t: f32,
    sin_t: f32,
    glide: f32,
    primed: bool,
    pitch_ready: bool,
    shifting: bool,
}

impl Network {
    /// Lines for `max_seconds`; the shifters too when `with_pitch` (several megabytes).
    pub fn prepare(&mut self, sample_rate: f64, max_seconds: f32, with_pitch: bool) {
        self.sr = if sample_rate > 0.0 {
            sample_rate
        } else {
            48_000.0
        };
        self.max_samples = ((self.sr * f64::from(max_seconds)).ceil() as usize + 8).max(64);
        self.lines = (0..MAX_LINES)
            .map(|_| {
                let mut l = FractionalDelayLine::default();
                l.prepare(1, self.max_samples);
                l
            })
            .collect();
        self.pitch_ready = with_pitch;
        self.shifters = if with_pitch {
            (0..MAX_LINES)
                .map(|_| {
                    let mut p = PitchShifter::default();
                    p.prepare(self.sr, MAX_GRAIN_MS);
                    p
                })
                .collect()
        } else {
            Vec::new()
        };
        self.reset();
    }

    pub fn reset(&mut self) {
        for l in &mut self.lines {
            l.reset();
        }
        for f in &mut self.filters {
            f.reset();
        }
        for p in &mut self.shifters {
            p.reset();
        }
        for (i, ph) in self.phase.iter_mut().enumerate() {
            *ph = i as f32 / MAX_LINES as f32;
        }
        self.primed = false;
    }

    pub fn set_settings(&mut self, s: &Settings) {
        let sr = self.sr;
        self.n = s.lines.clamp(2, MAX_LINES);
        for k in 0..self.n {
            let ms = line_length_ms(s, k);
            self.wanted[k] =
                ((f64::from(ms) * 0.001 * sr) as f32).clamp(2.0, (self.max_samples - 8) as f32);
            if s.hold {
                self.wanted[k] = self.wanted[k].round();
                self.target[k] = self.wanted[k];
            }
            if !self.primed {
                self.target[k] = self.wanted[k];
            }
            self.gain[k] = if s.hold {
                0.9999
            } else {
                10.0f32
                    .powf(-3.0 * self.wanted[k] / ((f64::from(s.decay_sec) * sr) as f32).max(1.0))
            };
            let (lo, hi) = if s.hold {
                (LOW_CUT_OFF_HZ, HIGH_CUT_OFF_HZ)
            } else {
                (s.low_cut_hz, s.high_cut_hz)
            };
            self.filters[k].set(lo, hi, sr);
        }
        self.lfo_inc = (f64::from(s.mod_rate_hz.max(0.0)) / sr) as f32;
        self.mod_samples = if s.hold {
            0.0
        } else {
            s.mod_depth * (0.004 * sr) as f32
        };
        let theta = s.diffusion.clamp(0.0, 1.0) * std::f32::consts::PI * 0.25;
        self.cos_t = theta.cos();
        self.sin_t = theta.sin();
        self.glide = (1.0 - (-1.0 / (0.060 * sr)).exp()) as f32;
        self.shifting = self.pitch_ready && s.pitch_active() && !s.hold;
        if self.shifting {
            for k in 0..self.n {
                let spread = if self.n > 1 {
                    2.0 * k as f32 / (self.n - 1) as f32 - 1.0
                } else {
                    0.0
                };
                self.shifters[k].set_semitones(s.shift_semis + spread * s.detune_cents / 100.0);
                self.shifters[k].set_grain_ms(sr, s.grain_ms);
            }
        }
        self.set = Some(*s);
        self.primed = true;
    }

    fn pan_for(&self, i: usize, width: f32) -> (f32, f32) {
        let n = self.n;
        let slot = if i.is_multiple_of(2) {
            i / 2
        } else {
            n - 1 - i / 2
        };
        let pos = if n > 1 {
            2.0 * slot as f32 / (n - 1) as f32 - 1.0
        } else {
            0.0
        };
        let pan = (pos * width).clamp(-1.0, 1.0);
        let angle = (pan + 1.0) * 0.25 * std::f32::consts::PI;
        (angle.cos(), angle.sin())
    }

    /// One mono send in, a stereo pair out.
    pub fn process(&mut self, feed: f32) -> (f32, f32) {
        let Some(set) = self.set else {
            return (0.0, 0.0);
        };
        let n = self.n;
        let mut y = [0.0f32; MAX_LINES];
        let mut mixed = [0.0f32; MAX_LINES];
        for k in 0..n {
            self.target[k] = if (self.wanted[k] - self.target[k]).abs() < 0.01 {
                self.wanted[k]
            } else {
                fma(self.wanted[k] - self.target[k], self.glide, self.target[k])
            };
            let wobble = self.mod_samples * (self.phase[k] * std::f32::consts::TAU).sin();
            let d = (self.target[k] + wobble).clamp(1.0, (self.max_samples - 4) as f32);
            y[k] = self.lines[k].read(0, d);
            mixed[k] = if self.shifting {
                self.shifters[k].process(0, y[k])
            } else {
                y[k]
            };
            self.phase[k] += self.lfo_inc;
            if self.phase[k] >= 1.0 {
                self.phase[k] -= 1.0;
            }
        }
        for pass in 0..3 {
            let mut k = pass % 2;
            while k < n {
                let (a, b) = (k, (k + 1) % n);
                if a != b {
                    let (x, z) = (mixed[a], mixed[b]);
                    mixed[a] = fma(x, self.cos_t, -(z * self.sin_t));
                    mixed[b] = fma(x, self.sin_t, z * self.cos_t);
                }
                k += 2;
            }
        }
        let (mut wet_l, mut wet_r) = (0.0f32, 0.0f32);
        for k in 0..n {
            let back = self.filters[k].process(mixed[k] * self.gain[k]);
            let input = if set.hold {
                0.0
            } else if k % 2 == 0 {
                feed
            } else {
                -feed
            };
            self.lines[k].write(0, input + back);
            let (l, r) = self.pan_for(k, set.width);
            wet_l = fma(y[k], l, wet_l);
            wet_r = fma(y[k], r, wet_r);
        }
        let norm = 1.0 / (n as f32).sqrt();
        (wet_l * norm, wet_r * norm)
    }
}

/// The echo pattern of an impulse over `seconds`, in `points` buckets, each the loudest sample in
/// it, scaled to the loudest (the C++ `renderEchoEnvelope`): what the editor draws.
pub fn echo_envelope(s: &Settings, sample_rate: f64, points: usize, seconds: f32) -> Vec<f32> {
    let mut out = vec![0.0f32; points];
    let longest = (0..MAX_LINES)
        .map(|i| line_length_ms(s, i))
        .fold(0.0f32, f32::max);
    let mut net = Network::default();
    net.prepare(sample_rate, longest * 0.001 + 0.05, s.pitch_active());
    net.set_settings(s);
    let total = points.max((f64::from(seconds) * net.sr) as usize);
    let mut loudest = 0.0f32;
    for i in 0..total {
        let (l, r) = net.process(if i == 0 { 1.0 } else { 0.0 });
        let mag = l.abs().max(r.abs());
        let bucket = (i * points / total).min(points - 1);
        out[bucket] = out[bucket].max(mag);
        loudest = loudest.max(mag);
    }
    if loudest > 0.0 {
        out.iter_mut().for_each(|v| *v /= loudest);
    }
    out
}

#[derive(Default)]
pub struct PlexDelay {
    sr: f64,
    network: Network,
    pre: FractionalDelayLine,
    pre_max: usize,
    mix_now: f32,
    trim_now: f32,
    input_env: f32,
    tail_env: f32,
}

impl Processor for PlexDelay {
    fn activate(&mut self, sample_rate: f64, _: u32) {
        self.sr = if sample_rate > 0.0 {
            sample_rate
        } else {
            48_000.0
        };
        self.network.prepare(self.sr, MAX_LINE_SECONDS, true);
        self.pre_max = ((self.sr * 0.5).ceil() as usize + 8).max(16);
        self.pre.prepare(2, self.pre_max);
        self.input_env = 0.0;
        self.tail_env = 0.0;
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
        let synced = p[SYNC] as f32 > 0.5;
        let tempo = if synced { block.tempo() } else { None };
        let base = base_ms(p, tempo.unwrap_or(120.0));
        block.set_meter(MS_SLOT, base);
        block.set_meter(
            KNOWN_SLOT,
            if !synced || tempo.is_some() { 1.0 } else { 0.0 },
        );
        self.network.set_settings(&Settings::of(p, base));
        let pre = ((p[PREDELAY] as f32 as f64 * 0.001 * self.sr) as f32)
            .clamp(0.0, (self.pre_max - 8) as f32);
        let wet_target = (p[MIX] as f32).clamp(0.0, 1.0);
        let trim_target = db_to_gain(p[OUTPUT] as f32);
        let smooth = (1.0 - (-1.0 / (0.02 * self.sr)).exp()) as f32;
        let dry_gain = if p[DRY_MUTE] as f32 >= 0.5 { 0.0 } else { 1.0 };
        let (mut in_peak, mut tail_peak) = (0.0f32, 0.0f32);
        for i in 0..n {
            let in_l = block.channel_mut(0)[i];
            let in_r = if chans > 1 {
                block.channel_mut(1)[i]
            } else {
                in_l
            };
            in_peak = in_peak.max(in_l.abs()).max(in_r.abs());
            self.pre.write(0, in_l);
            self.pre.write(1, in_r);
            let send = 0.5 * (self.pre.read(0, pre) + self.pre.read(1, pre));
            let (wl, wr) = self.network.process(send);
            tail_peak = tail_peak.max(wl.abs()).max(wr.abs());
            self.mix_now = fma(wet_target - self.mix_now, smooth, self.mix_now);
            self.trim_now = fma(trim_target - self.trim_now, smooth, self.trim_now);
            let wet = self.mix_now;
            let dry = (1.0 - wet) * dry_gain;
            block.channel_mut(0)[i] = fma(in_l, dry, wl * wet) * self.trim_now;
            if chans > 1 {
                block.channel_mut(1)[i] = fma(in_r, dry, wr * wet) * self.trim_now;
            }
        }
        let release = (-(n as f64) / (0.25 * self.sr)).exp() as f32;
        self.input_env = in_peak.max(self.input_env * release);
        self.tail_env = tail_peak.max(self.tail_env * release);
        block.set_meter(INPUT_SLOT, self.input_env);
        block.set_meter(TAIL_SLOT, self.tail_env);
    }
}
