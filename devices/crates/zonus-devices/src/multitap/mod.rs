//! The multitap delay (C++ `MultitapDevice`): up to eight taps on one line, each at a position (a
//! multiple of the base time, synced or in ms) with its own level and pan; one feedback path at the
//! base time with a low and a high cut in it. Taps read the mono sum of the line, so a tap's pan
//! places it rather than picking a side.
//!
//! Class B: the line is `linear_line::LinearLine`
//! and the cuts `eq::pass`.

use zonus_device_sdk::{Block, DeviceDef, ParamSpec, Processor};
use zonus_dsp::contract::mul_add as fma;

use crate::delay::{DIVISIONS, MODIFIERS, audible_passes, division_beats};
use crate::eq::{Pass, Tdf2, pass};
use crate::linear_line::LinearLine;

pub mod editor;

pub const MAX_TAPS: usize = 8;
pub const MIN_POS: f32 = 0.02;
pub const MAX_POS: f32 = 4.0;
pub const MAX_DELAY_SECONDS: f64 = 4.0;
const LOW_CUT_OFF_HZ: f32 = 20.0;
const HIGH_CUT_OFF_HZ: f32 = 20_000.0;

pub const ON: usize = 0;
pub const POS: usize = 1;
pub const LEVEL: usize = 2;
pub const PAN: usize = 3;
pub const PER_TAP: usize = 4;
pub const fn param(tap: usize, what: usize) -> usize {
    tap * PER_TAP + what
}
pub const SYNC: usize = MAX_TAPS * PER_TAP;
pub const TIME: usize = SYNC + 1;
pub const DIV: usize = SYNC + 2;
pub const DMOD: usize = SYNC + 3;
pub const FEEDBACK: usize = SYNC + 4;
pub const MIX: usize = SYNC + 5;
pub const LOW_CUT: usize = SYNC + 6;
pub const HIGH_CUT: usize = SYNC + 7;
pub const DRY_MUTE: usize = SYNC + 8;

/// The metering slots: the base time now (ms), and whether the host's tempo is known.
pub const MS_SLOT: usize = 0;
pub const KNOWN_SLOT: usize = 1;

macro_rules! tap {
    ($n:literal, $on:expr, $pos:expr, $lvl:expr, $pan:expr) => {
        [
            ParamSpec::bool(concat!("t", $n, "on"), concat!("Tap ", $n, " On"), $on),
            ParamSpec::float(
                concat!("t", $n, "pos"),
                concat!("Tap ", $n, " Position"),
                MIN_POS as f64,
                MAX_POS as f64,
                $pos,
            )
            .with_step(0.001),
            ParamSpec::float(
                concat!("t", $n, "lvl"),
                concat!("Tap ", $n, " Level"),
                0.0,
                1.0,
                $lvl,
            )
            .with_step(0.001),
            ParamSpec::float(
                concat!("t", $n, "pan"),
                concat!("Tap ", $n, " Pan"),
                -1.0,
                1.0,
                $pan,
            )
            .with_step(0.001),
        ]
    };
}

const fn all() -> [ParamSpec; SYNC + 9] {
    let taps = [
        tap!("1", true, 0.25, 0.9, -0.6),
        tap!("2", true, 0.5, 0.7, 0.6),
        tap!("3", true, 0.75, 0.55, -0.35),
        tap!("4", true, 1.0, 0.4, 0.35),
        tap!("5", false, 1.25, 0.3, -0.2),
        tap!("6", false, 1.5, 0.22, 0.2),
        tap!("7", false, 1.75, 0.16, -0.1),
        tap!("8", false, 2.0, 0.12, 0.1),
    ];
    let rest = [
        ParamSpec::bool("sync", "Tempo Sync", false),
        ParamSpec::float("time", "Base Time", 10.0, 4000.0, 500.0)
            .with_step(0.1)
            .with_skew(0.4)
            .with_unit("ms"),
        ParamSpec::choice("div", "Division", &DIVISIONS, 2),
        ParamSpec::choice("dmod", "Division Mod", &MODIFIERS, 0),
        ParamSpec::float("feedback", "Feedback", 0.0, 0.95, 0.0).with_step(0.001),
        ParamSpec::float("mix", "Mix", 0.0, 1.0, 0.35).with_step(0.001),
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
    let mut out = [rest[0]; SYNC + 9];
    let mut t = 0;
    while t < MAX_TAPS {
        let mut k = 0;
        while k < PER_TAP {
            out[t * PER_TAP + k] = taps[t][k];
            k += 1;
        }
        t += 1;
    }
    let mut k = 0;
    while k < 9 {
        out[SYNC + k] = rest[k];
        k += 1;
    }
    out
}

static PARAMS: [ParamSpec; SYNC + 9] = all();

pub static DEF: DeviceDef = DeviceDef {
    id: "multitap",
    name: "Multitap",
    category: "Time",
    features: &["audio-effect", "delay", "stereo"],
    params: &PARAMS,
    presets: Some(include_str!("../../../../resources/presets/multitap.json")),
    create: || Box::new(Multitap::default()),
    editor: Some(&editor::EDITOR),
    tail: Some(|p| tail_seconds(p, base_ms(p, 120.0))),
    meter_slots: 2,
    ..DeviceDef::DEFAULTS
};

pub fn base_ms(p: &[f64], bpm: f64) -> f32 {
    if p[SYNC] as f32 > 0.5 {
        (division_beats(p[DIV], p[DMOD]) * 60_000.0 / bpm.max(1.0)) as f32
    } else {
        p[TIME] as f32
    }
}

pub fn is_on(p: &[f64], t: usize) -> bool {
    p[param(t, ON)] as f32 > 0.5
}

/// The furthest tap plus the feedback's audible laps, capped at what the line holds.
pub fn tail_seconds(p: &[f64], base_ms: f32) -> f64 {
    let furthest = (0..MAX_TAPS)
        .filter(|t| is_on(p, *t))
        .map(|t| p[param(t, POS)] as f32)
        .fold(0.0f32, f32::max);
    let laps = audible_passes(p[FEEDBACK] as f32, p[MIX] as f32, 0.012, 32);
    (MAX_DELAY_SECONDS * f64::from(MAX_POS))
        .min(f64::from(base_ms) * f64::from(furthest + (laps - 1).max(0) as f32) / 1000.0)
}

#[derive(Default)]
pub struct Multitap {
    sr: f64,
    line: LinearLine,
    low_cut: [Tdf2; 2],
    high_cut: [Tdf2; 2],
    was_filtering: bool,
}

impl Processor for Multitap {
    fn activate(&mut self, sample_rate: f64, _: u32) {
        self.sr = if sample_rate > 0.0 {
            sample_rate
        } else {
            48_000.0
        };
        self.line.prepare(2, 1 << 19);
        self.low_cut = Default::default();
        self.high_cut = Default::default();
        self.was_filtering = false;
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
        let to_samples = self.sr as f32 * 0.001;
        let max_samples = (self.sr * MAX_DELAY_SECONDS) as f32;
        let mut live = [(0.0f32, 0.0f32, 0.0f32); MAX_TAPS];
        let mut m = 0;
        for t in 0..MAX_TAPS {
            if !is_on(p, t) {
                continue;
            }
            let s = (base * p[param(t, POS)] as f32 * to_samples).clamp(1.0, max_samples);
            let angle =
                ((p[param(t, PAN)] as f32).clamp(-1.0, 1.0) + 1.0) * 0.25 * std::f32::consts::PI;
            let lvl = p[param(t, LEVEL)] as f32;
            live[m] = (s, lvl * angle.cos(), lvl * angle.sin());
            m += 1;
        }
        let fb_samples = (base * to_samples).clamp(1.0, max_samples);
        let fb = p[FEEDBACK] as f32;
        let wet = p[MIX] as f32;
        let dry = (1.0 - wet) * if p[DRY_MUTE] as f32 >= 0.5 { 0.0 } else { 1.0 };
        let (lc, hc) = (p[LOW_CUT] as f32, p[HIGH_CUT] as f32);
        let filtering = lc > LOW_CUT_OFF_HZ || hc < HIGH_CUT_OFF_HZ;
        if filtering {
            if !self.was_filtering {
                self.low_cut.iter_mut().for_each(Tdf2::reset);
                self.high_cut.iter_mut().for_each(Tdf2::reset);
            }
            let top = (self.sr * 0.45) as f32;
            let q = std::f32::consts::FRAC_1_SQRT_2;
            let hp = pass(Pass::High, self.sr, lc.clamp(20.0, top), q);
            let lp = pass(Pass::Low, self.sr, hc.clamp(20.0, top), q);
            for ch in 0..2 {
                self.low_cut[ch].c = hp;
                self.high_cut[ch].c = lp;
            }
        }
        self.was_filtering = filtering;
        let stereo = chans > 1;
        for i in 0..n {
            let in_l = block.channel_mut(0)[i];
            let in_r = if stereo {
                block.channel_mut(1)[i]
            } else {
                in_l
            };
            let (mut wet_l, mut wet_r) = (0.0f32, 0.0f32);
            for &(s, gl, gr) in &live[..m] {
                let a = self.line.read(0, s);
                let b = if stereo { self.line.read(1, s) } else { a };
                let mono = if stereo { (a + b) * 0.5 } else { a };
                wet_l = fma(mono, gl, wet_l);
                wet_r = fma(mono, gr, wet_r);
            }
            let mut fb_l = self.line.read(0, fb_samples);
            let mut fb_r = if stereo {
                self.line.read(1, fb_samples)
            } else {
                fb_l
            };
            if filtering {
                fb_l = self.high_cut[0].process(self.low_cut[0].process(fb_l));
                fb_r = if stereo {
                    self.high_cut[1].process(self.low_cut[1].process(fb_r))
                } else {
                    fb_l
                };
            }
            self.line.push(0, fma(fb_l, fb, in_l));
            if stereo {
                self.line.push(1, fma(fb_r, fb, in_r));
            }
            block.channel_mut(0)[i] = fma(in_l, dry, wet_l * wet);
            if stereo {
                block.channel_mut(1)[i] = fma(in_r, dry, wet_r * wet);
            }
        }
    }
}
