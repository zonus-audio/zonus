//! The resonator (C++ `ResonatorDevice`): four tuned feedback loops, each a delay one period of
//! its frequency long with a band pass in the loop (LOCATION octaves above the fundamental, Q its
//! width), so the input rings at that pitch and its harmonics; the frequencies are intervals above a
//! root, set by hand or as a chord; each loop's feedback, level and pan its own, scaled by the
//! master controls. Every value glides (the delay over 30 ms, the rest over 20; the filter at the
//! block rate), so nothing clicks. Mono feeds every loop the sum; Stereo feeds 1 and 2 the left, 3
//! and 4 the right.
//!
//! Class A: our own DSP (`FractionalDelayLine`,
//! `bandpass.rs`); multiply-adds fused where clang fuses the C++.

use zonus_device_sdk::{Block, DeviceDef, ParamSpec, Processor};
use zonus_dsp::contract::mul_add as fma;
use zonus_dsp::delay_line::FractionalDelayLine;

use crate::bandpass::{BandpassSvf, bandpass_response};
use crate::compressor::gain_to_db;
use crate::crossover::pan_gains;
use crate::db::db_to_gain;

pub mod editor;

pub const RESONATORS: usize = 4;
pub const MIN_HZ: f32 = 20.0;
pub const MAX_HZ: f32 = 5000.0;
pub const MAX_FEEDBACK: f32 = 0.995;

pub const MODES: [&str; 2] = ["Manual", "Chord"];
pub const INPUTS: [&str; 2] = ["Mono", "Stereo"];
pub const CHORD_NAMES: [&str; 11] = [
    "Major",
    "Minor",
    "Major 7",
    "Minor 7",
    "Dominant 7",
    "Sus 2",
    "Sus 4",
    "Diminished",
    "Augmented",
    "Fifth",
    "Octaves",
];
/// The chords in semitones from the root, append-only (a preset stores the index).
pub const CHORDS: [[f32; RESONATORS]; 11] = [
    [0.0, 4.0, 7.0, 12.0],
    [0.0, 3.0, 7.0, 12.0],
    [0.0, 4.0, 7.0, 11.0],
    [0.0, 3.0, 7.0, 10.0],
    [0.0, 4.0, 7.0, 10.0],
    [0.0, 2.0, 7.0, 12.0],
    [0.0, 5.0, 7.0, 12.0],
    [0.0, 3.0, 6.0, 9.0],
    [0.0, 4.0, 8.0, 12.0],
    [0.0, 7.0, 12.0, 19.0],
    [-12.0, 0.0, 12.0, 24.0],
];

pub const MODE: usize = 0;
pub const CHORD: usize = 1;
pub const IN_MODE: usize = 2;
pub const ROOT: usize = 3;
pub const MFB: usize = 4;
pub const MQ: usize = 5;
pub const MPAN: usize = 6;
pub const MIX: usize = 7;
pub const OUTPUT: usize = 8;
pub const ON: usize = 0;
pub const OFF: usize = 1;
pub const FB: usize = 2;
pub const LOC: usize = 3;
pub const Q: usize = 4;
pub const LVL: usize = 5;
pub const PAN: usize = 6;
pub const PER: usize = 7;
pub const fn param(r: usize, what: usize) -> usize {
    9 + r * PER + what
}
pub const DRY_MUTE: usize = 9 + RESONATORS * PER;

/// The metering slots: each loop's ring (a peak envelope, its level included), then the input's.
pub const RING_SLOT: usize = 0;
pub const INPUT_SLOT: usize = RESONATORS;

macro_rules! res {
    ($n:literal, $off:expr, $pan:expr) => {
        [
            ParamSpec::bool(
                concat!("r", $n, "on"),
                concat!("Resonator ", $n, " On"),
                true,
            ),
            ParamSpec::float(
                concat!("r", $n, "off"),
                concat!("Resonator ", $n, " Interval"),
                -24.0,
                36.0,
                $off,
            )
            .with_step(0.01)
            .with_unit("st"),
            ParamSpec::float(
                concat!("r", $n, "fb"),
                concat!("Resonator ", $n, " Feedback"),
                0.0,
                MAX_FEEDBACK as f64,
                0.9,
            )
            .with_step(0.001),
            ParamSpec::float(
                concat!("r", $n, "loc"),
                concat!("Resonator ", $n, " Location"),
                0.0,
                4.0,
                0.0,
            )
            .with_step(0.01),
            ParamSpec::float(
                concat!("r", $n, "q"),
                concat!("Resonator ", $n, " Filter Q"),
                0.5,
                12.0,
                2.0,
            )
            .with_step(0.01),
            ParamSpec::float(
                concat!("r", $n, "lvl"),
                concat!("Resonator ", $n, " Level"),
                0.0,
                1.0,
                1.0,
            )
            .with_step(0.001),
            ParamSpec::float(
                concat!("r", $n, "pan"),
                concat!("Resonator ", $n, " Pan"),
                -1.0,
                1.0,
                $pan,
            )
            .with_step(0.001),
        ]
    };
}

const fn all() -> [ParamSpec; DRY_MUTE + 1] {
    let head = [
        ParamSpec::choice("mode", "Mode", &MODES, 0),
        ParamSpec::choice("chord", "Chord", &CHORD_NAMES, 0),
        ParamSpec::choice("inmode", "Input", &INPUTS, 0),
        ParamSpec::float("root", "Root", MIN_HZ as f64, 2000.0, 110.0)
            .with_skew(0.3)
            .with_unit("Hz"),
        ParamSpec::float("mfb", "Master Feedback", 0.0, 1.5, 1.0).with_step(0.001),
        ParamSpec::float("mq", "Master Q", 0.25, 4.0, 1.0).with_step(0.01),
        ParamSpec::float("mpan", "Master Pan", -1.0, 1.0, 1.0).with_step(0.001),
        ParamSpec::float("mix", "Mix", 0.0, 1.0, 0.5).with_step(0.001),
        ParamSpec::float("output", "Output", -24.0, 12.0, 0.0)
            .with_step(0.1)
            .with_unit("dB"),
    ];
    let rs = [
        res!("1", 0.0, -0.7),
        res!("2", 4.0, -0.25),
        res!("3", 7.0, 0.25),
        res!("4", 12.0, 0.7),
    ];
    let mut out = [head[0]; DRY_MUTE + 1];
    let mut i = 0;
    while i < 9 {
        out[i] = head[i];
        i += 1;
    }
    let mut r = 0;
    while r < RESONATORS {
        let mut k = 0;
        while k < PER {
            out[9 + r * PER + k] = rs[r][k];
            k += 1;
        }
        r += 1;
    }
    out[DRY_MUTE] = ParamSpec::bool("drymute", "Mute Dry", false);
    out
}

static PARAMS: [ParamSpec; DRY_MUTE + 1] = all();

pub static DEF: DeviceDef = DeviceDef {
    id: "resonator",
    name: "Resonator",
    category: "Modulation",
    features: &["audio-effect", "stereo"],
    params: &PARAMS,
    presets: Some(include_str!("../../../../resources/presets/resonator.json")),
    create: || Box::new(Resonator::default()),
    editor: Some(&editor::EDITOR),
    tail: Some(tail_seconds),
    meter_slots: RESONATORS + 1,
    ..DeviceDef::DEFAULTS
};

pub fn is_on(p: &[f64], r: usize) -> bool {
    p[param(r, ON)] as f32 > 0.5
}

pub fn chord_mode(p: &[f64]) -> bool {
    p[MODE] as f32 > 0.5
}

pub fn root_hz(p: &[f64]) -> f32 {
    (p[ROOT] as f32).clamp(MIN_HZ, 2000.0)
}

pub fn semitones(p: &[f64], r: usize) -> f32 {
    if chord_mode(p) {
        CHORDS[(p[CHORD] as f32 as i32).clamp(0, 10) as usize][r]
    } else {
        p[param(r, OFF)] as f32
    }
}

pub fn resonator_hz(p: &[f64], r: usize) -> f32 {
    (root_hz(p) * 2.0f32.powf(semitones(p, r) / 12.0)).clamp(MIN_HZ, MAX_HZ)
}

pub fn filter_hz(p: &[f64], r: usize) -> f32 {
    resonator_hz(p, r) * 2.0f32.powf((p[param(r, LOC)] as f32).clamp(0.0, 4.0))
}

pub fn feedback(p: &[f64], r: usize) -> f32 {
    (p[param(r, FB)] as f32 * p[MFB] as f32).clamp(0.0, MAX_FEEDBACK)
}

pub fn q_of(p: &[f64], r: usize) -> f32 {
    (p[param(r, Q)] as f32 * p[MQ] as f32).clamp(0.1, 48.0)
}

pub fn pan_of(p: &[f64], r: usize) -> f32 {
    (p[param(r, PAN)] as f32 * p[MPAN] as f32).clamp(-1.0, 1.0)
}

pub fn level(p: &[f64], r: usize) -> f32 {
    (p[param(r, LVL)] as f32).clamp(0.0, 1.0)
}

/// How long loop `r` takes to fall 60 dB, s (600 for a loop that never does).
pub fn decay_seconds(p: &[f64], r: usize) -> f32 {
    let fb = feedback(p, r);
    if fb <= 0.0 {
        return 0.0;
    }
    if fb >= 0.9999 {
        return 600.0;
    }
    (0.001f32.ln() / fb.ln()) / resonator_hz(p, r).max(1.0)
}

pub fn tail_seconds(p: &[f64]) -> f64 {
    let longest = (0..RESONATORS)
        .filter(|r| is_on(p, *r))
        .map(|r| f64::from(decay_seconds(p, r)))
        .fold(0.0, f64::max);
    longest.min(30.0)
}

/// Loop `r`'s response at `hz`, (re, im): the band pass and the interpolated delay in a feedback
/// loop, scaled by `1 - feedback` (C++ `loopResponse`), at rate `sr`.
pub fn loop_response(p: &[f64], r: usize, hz: f64, sr: f64) -> (f64, f64) {
    let max_delay = ((sr / f64::from(MIN_HZ)).ceil() + 4.0).max(16.0);
    let fb = f64::from(feedback(p, r));
    let loop_len = (sr / f64::from(resonator_hz(p, r))).clamp(2.0, max_delay);
    let (br, bi) = bandpass_response(f64::from(filter_hz(p, r)), f64::from(q_of(p, r)), hz, sr);
    // The delay with its linear interpolator: e^{-jw(floor+1)} ((1 - frac) + frac e^{-jw}).
    let arg = (loop_len - 1.0).max(0.0);
    let (whole, frac) = (arg.floor(), arg - arg.floor());
    let w = std::f64::consts::TAU * hz / sr;
    let (pr, pi) = ((-w * (whole + 1.0)).cos(), (-w * (whole + 1.0)).sin());
    let (ir, ii) = ((1.0 - frac) + frac * (-w).cos(), frac * (-w).sin());
    let (dr, di) = (pr * ir - pi * ii, pr * ii + pi * ir);
    let (or, oi) = (br * dr - bi * di, br * di + bi * dr);
    let (den_r, den_i) = (1.0 - fb * or, -fb * oi);
    let d2 = den_r * den_r + den_i * den_i;
    if d2.sqrt() < 1.0e-12 {
        return (0.0, 0.0);
    }
    let (nr, ni) = ((1.0 - fb) * or, (1.0 - fb) * oi);
    (
        (nr * den_r + ni * den_i) / d2,
        (ni * den_r - nr * den_i) / d2,
    )
}

/// The whole device's response at `hz` on `channel`, dB, the dry and the output included.
pub fn response_db(p: &[f64], hz: f32, channel: usize, sr: f64) -> f32 {
    let wet = (p[MIX] as f32).clamp(0.0, 1.0);
    let dry = (1.0 - wet) * if p[DRY_MUTE] >= 0.5 { 0.0 } else { 1.0 };
    let (mut re, mut im) = (f64::from(dry), 0.0f64);
    for r in (0..RESONATORS).filter(|r| is_on(p, *r)) {
        let (l, rr) = pan_gains(pan_of(p, r));
        let g = f64::from(level(p, r) * if channel == 1 { rr } else { l }) * f64::from(wet);
        let (a, b) = loop_response(p, r, f64::from(hz), sr);
        re += g * a;
        im += g * b;
    }
    gain_to_db(
        (re * re + im * im).sqrt() as f32 * db_to_gain(p[OUTPUT] as f32),
        -120.0,
    )
}

/// A one-pole glide, so a value that jumps does not click.
#[derive(Clone, Copy, Debug)]
struct Glide {
    value: f32,
    target: f32,
    coef: f32,
}

impl Default for Glide {
    fn default() -> Self {
        Self {
            value: 0.0,
            target: 0.0,
            coef: 0.01,
        }
    }
}

impl Glide {
    fn set_time(&mut self, seconds: f64, rate: f64) {
        self.coef = (1.0 - (-1.0 / (seconds * rate).max(1.0)).exp()) as f32;
    }
    fn snap(&mut self, v: f32) {
        self.target = v;
        self.value = v;
    }
    fn next(&mut self) -> f32 {
        self.value = fma(self.target - self.value, self.coef, self.value);
        self.value
    }
}

#[derive(Default)]
pub struct Resonator {
    sr: f64,
    max_block: u32,
    max_delay: usize,
    lines: Vec<FractionalDelayLine>,
    filters: [BandpassSvf; RESONATORS],
    delay: [Glide; RESONATORS],
    fb: [Glide; RESONATORS],
    left: [Glide; RESONATORS],
    right: [Glide; RESONATORS],
    filter: [Glide; RESONATORS],
    mix: Glide,
    out: Glide,
    ring: [f32; RESONATORS],
    input: f32,
}

impl Processor for Resonator {
    fn activate(&mut self, sample_rate: f64, max_frames: u32) {
        self.sr = if sample_rate > 0.0 {
            sample_rate
        } else {
            48_000.0
        };
        self.max_block = max_frames.max(1);
        self.max_delay = ((self.sr / f64::from(MIN_HZ)).ceil() as usize + 4).max(16);
        self.lines = (0..RESONATORS)
            .map(|_| {
                let mut l = FractionalDelayLine::default();
                l.prepare(1, self.max_delay);
                l
            })
            .collect();
        self.ring = [0.0; RESONATORS];
        self.input = 0.0;
    }

    fn prime(&mut self, p: &[f64]) {
        let sr = self.sr;
        for r in 0..RESONATORS {
            self.filters[r].reset();
            self.filters[r].set(f64::from(filter_hz(p, r)), f64::from(q_of(p, r)), sr);
            self.delay[r].set_time(0.030, sr);
            self.delay[r].snap(
                ((sr / f64::from(resonator_hz(p, r))) as f32).clamp(2.0, self.max_delay as f32),
            );
            self.fb[r].set_time(0.020, sr);
            self.fb[r].snap(feedback(p, r));
            let (l, rr) = pan_gains(pan_of(p, r));
            let lvl = if is_on(p, r) { level(p, r) } else { 0.0 };
            self.left[r].set_time(0.020, sr);
            self.left[r].snap(lvl * l);
            self.right[r].set_time(0.020, sr);
            self.right[r].snap(lvl * rr);
            self.filter[r].set_time(0.030, sr / f64::from(self.max_block));
            self.filter[r].snap(filter_hz(p, r));
        }
        self.mix.set_time(0.020, sr);
        self.mix.snap((p[MIX] as f32).clamp(0.0, 1.0));
        self.out.set_time(0.020, sr);
        self.out.snap(db_to_gain(p[OUTPUT] as f32));
    }

    fn process(&mut self, block: &mut Block, p: &[f64]) {
        let chans = block.channels().min(2);
        let n = block.frames();
        if chans == 0 || n == 0 || self.lines.len() < RESONATORS {
            return;
        }
        let stereo_in = p[IN_MODE] as f32 > 0.5;
        let mut loop_peak = [0.0f32; RESONATORS];
        let mut block_level = [0.0f32; RESONATORS];
        let mut active = [false; RESONATORS];
        let mut in_peak = 0.0f32;
        for r in 0..RESONATORS {
            active[r] = is_on(p, r);
            self.filter[r].target = filter_hz(p, r);
            let f = self.filter[r].next();
            self.filters[r].set(f64::from(f), f64::from(q_of(p, r)), self.sr);
            self.delay[r].target = ((self.sr / f64::from(resonator_hz(p, r))) as f32)
                .clamp(2.0, self.max_delay as f32);
            self.fb[r].target = feedback(p, r);
            let (l, rr) = pan_gains(pan_of(p, r));
            let lvl = if active[r] { level(p, r) } else { 0.0 };
            block_level[r] = lvl;
            self.left[r].target = lvl * l;
            self.right[r].target = lvl * rr;
        }
        self.mix.target = (p[MIX] as f32).clamp(0.0, 1.0);
        self.out.target = db_to_gain(p[OUTPUT] as f32);
        let dry_gain = if p[DRY_MUTE] as f32 >= 0.5 { 0.0 } else { 1.0 };
        for i in 0..n {
            let in_l = block.channel_mut(0)[i];
            let in_r = if chans > 1 {
                block.channel_mut(1)[i]
            } else {
                in_l
            };
            let mono = 0.5 * (in_l + in_r);
            in_peak = in_peak.max(in_l.abs()).max(in_r.abs());
            let wet = self.mix.next();
            let (mut wet_l, mut wet_r) = (0.0f32, 0.0f32);
            for r in 0..RESONATORS {
                let d = self.delay[r].next();
                let fb = self.fb[r].next();
                let gl = self.left[r].next();
                let gr = self.right[r].next();
                if !active[r] && gl < 1.0e-5 && gr < 1.0e-5 {
                    continue;
                }
                let v = self.lines[r].read(0, (d - 1.0).max(0.0));
                let b = self.filters[r].process(v);
                let src = if stereo_in {
                    if r < 2 { in_l } else { in_r }
                } else {
                    mono
                };
                self.lines[r].write(0, fma(src, 1.0 - fb, fb * b));
                loop_peak[r] = loop_peak[r].max(b.abs());
                wet_l = fma(b, gl, wet_l);
                wet_r = fma(b, gr, wet_r);
            }
            let trim = self.out.next();
            let dry = (1.0 - wet) * dry_gain;
            block.channel_mut(0)[i] = fma(in_l, dry, wet_l * wet) * trim;
            if chans > 1 {
                block.channel_mut(1)[i] = fma(in_r, dry, wet_r * wet) * trim;
            }
        }
        let release = (-(n as f64) / (0.25 * self.sr)).exp() as f32;
        for r in 0..RESONATORS {
            self.ring[r] = (loop_peak[r] * block_level[r]).max(self.ring[r] * release);
            block.set_meter(RING_SLOT + r, self.ring[r]);
        }
        self.input = in_peak.max(self.input * release);
        block.set_meter(INPUT_SLOT, self.input);
    }
}
