//! The delay (C++ `DelayDevice`): a stereo delay with feedback, ping-pong, a right-channel offset
//! and a low and high cut in the feedback path, its time in milliseconds or synced to the host's
//! tempo by a note value (straight, dotted, triplet). Each side's time glides to a new value over
//! 60 ms (a linear ramp, the C++ `SmoothedValue`), so a moved time is a pitch glide, not a click. A
//! mono insert runs the left side alone, with nothing to cross or offset.
//!
//! Class B: the line is `linear_line::LinearLine`
//! and the cuts `eq::pass`. Not
//! `zonus-fx::stereo_delay` (FM Six's, from the same C++): its line reads otherwise once a time
//! glides faster than a sample a sample, and the null test heard it at -7.8 dBFS.

use zonus_device_sdk::{Block, DeviceDef, ParamSpec, Processor};
use zonus_dsp::contract::mul_add as fma;

use crate::eq::{Pass, Tdf2, pass};
use crate::linear_line::LinearLine;

pub const MAX_DELAY_SECONDS: f64 = 4.0;
/// 0.06 in `f32`, as the C++ holds it: 2879 steps at 48 kHz, not 2880.
const TIME_GLIDE_SECONDS: f64 = 0.06f32 as f64;
const LOW_CUT_OFF_HZ: f32 = 20.5;
const HIGH_CUT_OFF_HZ: f32 = 19_500.0;

pub mod editor;
pub mod mini;

pub const DIVISIONS: [&str; 6] = ["1/1", "1/2", "1/4", "1/8", "1/16", "1/32"];
pub const MODIFIERS: [&str; 3] = ["Straight", "Dotted", "Triplet"];
pub const MODES: [&str; 2] = ["Stereo", "Ping-Pong"];
const DIVISION_BEATS: [f64; 6] = [4.0, 2.0, 1.0, 0.5, 0.25, 0.125];

pub const SYNC: usize = 0;
pub const TIME: usize = 1;
pub const DIV: usize = 2;
pub const DMOD: usize = 3;
pub const FEEDBACK: usize = 4;
pub const MIX: usize = 5;
pub const MODE: usize = 6;
pub const OFFSET: usize = 7;
pub const LOW_CUT: usize = 8;
pub const HIGH_CUT: usize = 9;
pub const DRY_MUTE: usize = 10;

/// The metering slots: the time the left side runs at now (ms), the host's tempo (bpm), and
/// whether that tempo is the host's (1) or assumed 120 (0).
pub const MS_SLOT: usize = 0;
pub const BPM_SLOT: usize = 1;
pub const KNOWN_SLOT: usize = 2;

static PARAMS: [ParamSpec; 11] = [
    ParamSpec::bool("sync", "Tempo Sync", false),
    ParamSpec::float("time", "Time", 1.0, 4000.0, 300.0)
        .with_step(0.1)
        .with_skew(0.4)
        .with_unit("ms"),
    ParamSpec::choice("div", "Division", &DIVISIONS, 3),
    ParamSpec::choice("dmod", "Division Mod", &MODIFIERS, 0),
    ParamSpec::float("feedback", "Feedback", 0.0, 0.95, 0.35).with_step(0.001),
    ParamSpec::float("mix", "Mix", 0.0, 1.0, 0.3).with_step(0.001),
    ParamSpec::choice("mode", "Mode", &MODES, 0),
    ParamSpec::float("offset", "Offset", -50.0, 50.0, 0.0).with_step(0.1),
    ParamSpec::float("lowcut", "Low Cut", 20.0, 2000.0, 20.0)
        .with_step(1.0)
        .with_skew(0.35)
        .with_unit("Hz"),
    ParamSpec::float("highcut", "High Cut", 200.0, 20_000.0, 20_000.0)
        .with_step(1.0)
        .with_skew(0.35)
        .with_unit("Hz"),
    ParamSpec::bool("drymute", "Mute Dry", false),
];

pub static DEF: DeviceDef = DeviceDef {
    id: "delay",
    name: "Delay",
    category: "Time",
    features: &["audio-effect", "delay", "stereo"],
    params: &PARAMS,
    presets: Some(include_str!("../../../../resources/presets/delay.json")),
    create: || Box::new(Delay::default()),
    editor: Some(&editor::EDITOR),
    tail: Some(|p| tail_ms(base_ms(p, 120.0), p) / 1000.0),
    meter_slots: 3,
    mini_view: Some(mini::make),
    ..DeviceDef::DEFAULTS
};

/// A note value in beats: the division, dotted (1.5x) or a triplet (2/3).
pub fn division_beats(division: f64, modifier: f64) -> f64 {
    let base = DIVISION_BEATS[(division as f32 as i32).clamp(0, 5) as usize];
    match (modifier as f32 as i32).clamp(0, 2) {
        1 => base * 1.5,
        2 => base * 2.0 / 3.0,
        _ => base,
    }
}

/// The left side's time, ms: the knob, or the note value at `bpm` while synced.
pub fn base_ms(p: &[f64], bpm: f64) -> f32 {
    if p[SYNC] as f32 > 0.5 {
        (division_beats(p[DIV], p[DMOD]) * 60_000.0 / bpm.max(1.0)) as f32
    } else {
        p[TIME] as f32
    }
}

/// How many times round the loop is still worth counting: `amp * feedback^(n-1)` above `floor`
/// (C++ `decay::audiblePasses`).
pub fn audible_passes(feedback: f32, start: f32, floor: f32, max: i32) -> i32 {
    let fb = feedback.clamp(0.0, 0.999);
    let amp = start.max(0.0);
    if amp < floor || fb < 0.001 || floor <= 0.0 {
        return 1;
    }
    ((1.0 + (floor / amp).ln() / fb.ln()).floor() as i32).clamp(1, max.max(1))
}

/// When the last audible repeat lands, ms: under ping-pong the two sides' times alternate.
pub fn tail_ms(left_ms: f32, p: &[f64]) -> f64 {
    let left = f64::from(left_ms.max(0.0));
    let right = left * (1.0 + f64::from((p[OFFSET] as f32).clamp(-50.0, 50.0)) * 0.01);
    let ping_pong = p[MODE] as f32 > 0.5;
    let mut total = 0.0;
    let mut on_right = false;
    for _ in 0..audible_passes(p[FEEDBACK] as f32, p[MIX] as f32, 0.012, 32) {
        total += if on_right { right } else { left };
        if ping_pong {
            on_right = !on_right;
        }
    }
    total
}

/// Equal within a relative epsilon, or both tiny.
pub fn approximately_equal(a: f32, b: f32) -> bool {
    let diff = (a - b).abs();
    diff <= f32::MIN_POSITIVE || diff <= f32::EPSILON * a.abs().max(b.abs())
}

/// A linear ramp to a target over a fixed number of samples (the C++ `SmoothedValue<float>`).
#[derive(Clone, Copy, Debug, Default)]
pub struct Ramp {
    current: f32,
    target: f32,
    step: f32,
    countdown: i32,
    steps: i32,
}

impl Ramp {
    pub fn reset(&mut self, sample_rate: f64, seconds: f64) {
        self.steps = (seconds * sample_rate).floor() as i32;
        self.set_now(self.target);
    }

    pub fn set_now(&mut self, v: f32) {
        self.target = v;
        self.current = v;
        self.countdown = 0;
    }

    pub fn set_target(&mut self, v: f32) {
        if approximately_equal(v, self.target) {
            return;
        }
        if self.steps <= 0 {
            self.set_now(v);
            return;
        }
        self.target = v;
        self.countdown = self.steps;
        self.step = (self.target - self.current) / self.countdown as f32;
    }

    pub fn next_value(&mut self) -> f32 {
        if self.countdown <= 0 {
            return self.target;
        }
        self.countdown -= 1;
        if self.countdown > 0 {
            self.current += self.step;
        } else {
            self.current = self.target;
        }
        self.current
    }
}

#[derive(Default)]
pub struct Delay {
    sr: f64,
    line: LinearLine,
    times: [Ramp; 2],
    low_cut: [Tdf2; 2],
    high_cut: [Tdf2; 2],
    was_filtering: bool,
    snap: bool,
}

impl Delay {
    fn shape(&mut self, ch: usize, v: f32, filtering: bool) -> f32 {
        if filtering {
            self.high_cut[ch].process(self.low_cut[ch].process(v))
        } else {
            v
        }
    }
}

impl Processor for Delay {
    fn activate(&mut self, sample_rate: f64, _: u32) {
        self.sr = sample_rate;
        self.line
            .prepare(2, (sample_rate * MAX_DELAY_SECONDS) as usize + 2);
        self.low_cut = Default::default();
        self.high_cut = Default::default();
        self.was_filtering = false;
        for t in &mut self.times {
            t.reset(sample_rate, TIME_GLIDE_SECONDS);
        }
        self.snap = true;
    }

    fn process(&mut self, block: &mut Block, p: &[f64]) {
        let sr = self.sr;
        if sr <= 0.0 {
            return;
        }
        let synced = p[SYNC] as f32 > 0.5;
        let tempo = if synced { block.tempo() } else { None };
        let known = !synced || tempo.is_some();
        let bpm = tempo.unwrap_or(120.0);
        let base = base_ms(p, bpm);
        let max_samples = (sr * MAX_DELAY_SECONDS) as f32;
        let to_samples = sr as f32 * 0.001;
        let off = (p[OFFSET] as f32).clamp(-50.0, 50.0) * 0.01;
        let target_l = (base * to_samples).clamp(1.0, max_samples);
        let target_r = (base * (1.0 + off) * to_samples).clamp(1.0, max_samples);
        if self.snap {
            self.times[0].set_now(target_l);
            self.times[1].set_now(target_r);
            self.snap = false;
        } else {
            self.times[0].set_target(target_l);
            self.times[1].set_target(target_r);
        }
        block.set_meter(
            MS_SLOT,
            base.clamp(1.0, (MAX_DELAY_SECONDS * 1000.0) as f32),
        );
        block.set_meter(BPM_SLOT, bpm as f32);
        block.set_meter(KNOWN_SLOT, if known { 1.0 } else { 0.0 });
        let fb = p[FEEDBACK] as f32;
        let wet = p[MIX] as f32;
        let dry = (1.0 - wet) * if p[DRY_MUTE] as f32 >= 0.5 { 0.0 } else { 1.0 };
        let ping_pong = p[MODE] as f32 > 0.5;
        let (lc, hc) = (p[LOW_CUT] as f32, p[HIGH_CUT] as f32);
        let filtering = lc > LOW_CUT_OFF_HZ || hc < HIGH_CUT_OFF_HZ;
        if filtering {
            if !self.was_filtering {
                self.low_cut.iter_mut().for_each(Tdf2::reset);
                self.high_cut.iter_mut().for_each(Tdf2::reset);
            }
            let top = (sr * 0.45) as f32;
            let q = std::f32::consts::FRAC_1_SQRT_2;
            let hp = pass(Pass::High, sr, lc.clamp(20.0, top), q);
            let lp = pass(Pass::Low, sr, hc.clamp(20.0, top), q);
            for ch in 0..2 {
                self.low_cut[ch].c = hp;
                self.high_cut[ch].c = lp;
            }
        }
        self.was_filtering = filtering;
        let chans = block.channels().min(2);
        let n = block.frames();
        if chans == 0 || n == 0 {
            return;
        }
        if chans == 1 {
            // A mono insert: nothing to cross, nothing to offset.
            for i in 0..n {
                let x = block.channel_mut(0)[i];
                let d = self.times[0].next_value();
                let raw = self.line.read(0, d);
                let echo = self.shape(0, raw, filtering);
                self.line.push(0, fma(echo, fb, x));
                block.channel_mut(0)[i] = fma(x, dry, echo * wet);
            }
            return;
        }
        for i in 0..n {
            let dl = self.times[0].next_value();
            let raw_l = self.line.read(0, dl);
            let echo_l = self.shape(0, raw_l, filtering);
            let dr = self.times[1].next_value();
            let raw_r = self.line.read(1, dr);
            let echo_r = self.shape(1, raw_r, filtering);
            let (in_l, in_r) = (block.channel_mut(0)[i], block.channel_mut(1)[i]);
            self.line
                .push(0, fma(if ping_pong { echo_r } else { echo_l }, fb, in_l));
            self.line
                .push(1, fma(if ping_pong { echo_l } else { echo_r }, fb, in_r));
            block.channel_mut(0)[i] = fma(in_l, dry, echo_l * wet);
            block.channel_mut(1)[i] = fma(in_r, dry, echo_r * wet);
        }
    }
}
