//! Tone match (C++ `ToneMatchDevice`): listen to a reference, listen to yourself, and build the EQ
//! curve that takes one to the other. Twenty-four log-spaced bands; while LEARN REFERENCE is on
//! the reference's average energy in each band is gathered, while LEARN SOURCE the track's; MATCH
//! (the editor) writes the difference into twenty-four parameters, which a bank of peaks on the
//! same frequencies applies. The analysis bank is the correction bank's grid, so a band's
//! measurement and its filter are the same band. The captured difference is parameters (saved,
//! automated, undone); AMOUNT, SMOOTHING, the limits and the range shape it live.
//!
//! What was heard is published in metering slots for the editor; FORGET is a signal (0) from the
//! editor (C++ `clearLearned`). The reference comes from the sidechain; the C++ takes the track
//! while no sidechain is routed, which a plug-in is not told, so here the track stands in until the
//! sidechain has carried anything since activation.
//!
//! Class B: the correction's coefficients are
//! the cookbook's (`eq::coefficients`); the analysis bank is our own `BandpassSvf`.

use zonus_device_sdk::{Block, DeviceDef, ParamSpec, Processor};
use zonus_dsp::contract::mul_add as fma;

use crate::bandpass::BandpassSvf;
use crate::compressor::gain_to_db;
use crate::db::db_to_gain;
use crate::eq::{BandSettings, Shape, Tdf2, bandwidth_octaves_to_q, coefficients};

pub mod editor;

pub const BANDS: usize = 24;
pub const LO_HZ: f32 = 25.0;
pub const HI_HZ: f32 = 16_000.0;
pub const MAX_MATCH_DB: f32 = 30.0;
pub const FLOOR_DB: f32 = -100.0;

/// Band `i`'s captured difference.
pub const fn matched(i: usize) -> usize {
    i
}
pub const LEARN_REF: usize = BANDS;
pub const LEARN_SRC: usize = BANDS + 1;
pub const AMOUNT: usize = BANDS + 2;
pub const SMOOTH: usize = BANDS + 3;
pub const MAX_BOOST: usize = BANDS + 4;
pub const MAX_CUT: usize = BANDS + 5;
pub const LO_FREQ: usize = BANDS + 6;
pub const HI_FREQ: usize = BANDS + 7;
pub const MIX: usize = BANDS + 8;
pub const OUTPUT: usize = BANDS + 9;
pub const DRY_MUTE: usize = BANDS + 10;

/// The metering slots: each band's reference level and source level heard (dBFS, the floor when
/// nothing was), then how many frames of each were heard.
pub const REF_SLOT: usize = 0;
pub const SRC_SLOT: usize = BANDS;
pub const REF_COUNT_SLOT: usize = 2 * BANDS;
pub const SRC_COUNT_SLOT: usize = 2 * BANDS + 1;

/// The editor's signal: forget what was heard.
pub const FORGET: u32 = 0;

macro_rules! m {
    ($n:literal) => {
        ParamSpec::float(
            concat!("m", $n),
            concat!("Match ", $n),
            -MAX_MATCH_DB as f64,
            MAX_MATCH_DB as f64,
            0.0,
        )
        .with_step(0.01)
        .with_unit("dB")
    };
}

static PARAMS: [ParamSpec; BANDS + 11] = [
    m!("1"),
    m!("2"),
    m!("3"),
    m!("4"),
    m!("5"),
    m!("6"),
    m!("7"),
    m!("8"),
    m!("9"),
    m!("10"),
    m!("11"),
    m!("12"),
    m!("13"),
    m!("14"),
    m!("15"),
    m!("16"),
    m!("17"),
    m!("18"),
    m!("19"),
    m!("20"),
    m!("21"),
    m!("22"),
    m!("23"),
    m!("24"),
    ParamSpec::bool("learnref", "Learn Reference", false),
    ParamSpec::bool("learnsrc", "Learn Source", false),
    ParamSpec::float("amount", "Amount", 0.0, 1.0, 1.0).with_step(0.001),
    ParamSpec::float("smooth", "Smoothing", 0.0, 2.0, 0.5)
        .with_step(0.01)
        .with_unit("oct"),
    ParamSpec::float("maxboost", "Max Boost", 0.0, 24.0, 12.0)
        .with_step(0.1)
        .with_unit("dB"),
    ParamSpec::float("maxcut", "Max Cut", 0.0, 24.0, 12.0)
        .with_step(0.1)
        .with_unit("dB"),
    ParamSpec::float("lofreq", "Low Limit", 20.0, 500.0, 40.0)
        .with_step(1.0)
        .with_skew(0.5)
        .with_unit("Hz"),
    ParamSpec::float("hifreq", "High Limit", 2000.0, 20_000.0, 16_000.0)
        .with_step(1.0)
        .with_skew(0.5)
        .with_unit("Hz"),
    ParamSpec::float("mix", "Mix", 0.0, 1.0, 1.0).with_step(0.001),
    ParamSpec::float("output", "Output", -24.0, 12.0, 0.0)
        .with_step(0.1)
        .with_unit("dB"),
    ParamSpec::bool("drymute", "Mute Dry", false),
];

pub static DEF: DeviceDef = DeviceDef {
    id: "tonematch",
    name: "Tone Match",
    category: "EQ",
    features: &["audio-effect", "equalizer", "stereo"],
    params: &PARAMS,
    presets: Some(include_str!("../../../../resources/presets/tonematch.json")),
    create: || Box::new(ToneMatch::default()),
    editor: Some(&editor::EDITOR),
    sidechains: &["Sidechain"],
    // Claimed while a reference is being learned from it.
    sidechain_in_use: Some(|p, input| input == 0 && p[LEARN_REF] as f32 > 0.5),
    meter_slots: 2 * BANDS + 2,
    ..DeviceDef::DEFAULTS
};

/// Band `i`'s centre: log-spaced, so every band is the same musical width.
pub fn band_hz(i: usize) -> f32 {
    let t = i.min(BANDS - 1) as f32 / (BANDS - 1) as f32;
    LO_HZ * (HI_HZ / LO_HZ).powf(t)
}

/// The bands' Q: their own width is their spacing.
pub fn band_q() -> f32 {
    let per_band = (HI_HZ / LO_HZ).log2() / (BANDS - 1) as f32;
    bandwidth_octaves_to_q(per_band.max(0.05))
}

fn captured(p: &[f64], i: usize) -> f32 {
    (p[matched(i)] as f32).clamp(-MAX_MATCH_DB, MAX_MATCH_DB)
}

/// What the controls make of band `i`'s capture: smoothed across neighbours (a triangle of
/// SMOOTHING octaves), scaled by AMOUNT, limited, and nothing outside the range (C++ `appliedDb`).
pub fn applied_db(p: &[f64], i: usize) -> f32 {
    let octaves = (p[SMOOTH] as f32).clamp(0.0, 2.0);
    let per_band = (HI_HZ / LO_HZ).log2() / (BANDS - 1) as f32;
    let reach = ((octaves / per_band.max(0.01)).round() as i32).clamp(0, BANDS as i32 - 1);
    let (mut sum, mut weight) = (0.0f32, 0.0f32);
    for k in -reach..=reach {
        let j = i as i32 + k;
        if !(0..BANDS as i32).contains(&j) {
            continue;
        }
        let w = 1.0 - (k as f32).abs() / (reach + 1) as f32;
        sum = fma(captured(p, j as usize), w, sum);
        weight += w;
    }
    let mut db = if weight > 0.0 {
        sum / weight
    } else {
        captured(p, i)
    };
    db *= (p[AMOUNT] as f32).clamp(0.0, 1.0);
    db = db.clamp(
        -(p[MAX_CUT] as f32).clamp(0.0, 24.0),
        (p[MAX_BOOST] as f32).clamp(0.0, 24.0),
    );
    let hz = band_hz(i);
    let (lo, hi) = (
        (p[LO_FREQ] as f32).clamp(20.0, 500.0),
        (p[HI_FREQ] as f32).clamp(2000.0, 20_000.0),
    );
    if hz < lo || hz > hi { 0.0 } else { db }
}

fn peak(i: usize, db: f32, q: f32) -> BandSettings {
    BandSettings {
        shape: Shape::Peak,
        freq_hz: band_hz(i),
        gain_db: db,
        q,
    }
}

/// What a flat target of +6 dB comes out as through the bank, over 6: neighbours add, so one
/// factor makes a flat curve exact (measured off the coefficients, at the middle band).
pub fn compensation(sr: f64) -> f32 {
    const PROBE_DB: f32 = 6.0;
    let q = band_q();
    let at = f64::from(band_hz(BANDS / 2));
    let mag: f64 = (0..BANDS)
        .map(|i| coefficients(&peak(i, PROBE_DB, q), sr).magnitude(sr, at))
        .product();
    let achieved = gain_to_db(mag as f32, -60.0);
    if achieved > 0.1 {
        PROBE_DB / achieved
    } else {
        1.0
    }
}

/// The achieved curve at `hz`, dB, off the coefficients the audio builds (C++ `responseDbAt`).
pub fn response_db(p: &[f64], hz: f32, sr: f64, comp: f32) -> f32 {
    let q = band_q();
    let mag: f64 = (0..BANDS)
        .map(|i| applied_db(p, i) * comp)
        .enumerate()
        .filter(|(_, db)| db.abs() >= 0.001)
        .map(|(i, db)| coefficients(&peak(i, db, q), sr).magnitude(sr, f64::from(hz)))
        .product();
    gain_to_db(mag as f32, -60.0) + p[OUTPUT] as f32
}

/// Levels heard, from a power sum over a count of frames: dBFS, the floor for nothing.
pub fn heard_db(power: f32, count: f32) -> f32 {
    if count < 1.0 {
        FLOOR_DB
    } else {
        gain_to_db((power / count).sqrt(), FLOOR_DB)
    }
}

/// The difference MATCH writes from what was heard: per band, reference minus source, the two
/// levelled against each other first (a louder reference is not a tone difference), no opinion
/// where either side heard nothing (C++ `captureMatch`). `None` before both sides were heard.
pub fn capture(
    reference: &[f32; BANDS],
    source: &[f32; BANDS],
    heard: (bool, bool),
) -> Option<[f32; BANDS]> {
    if !(heard.0 && heard.1) {
        return None;
    }
    let silent = |r: f32, s: f32| r <= FLOOR_DB + 1.0 || s <= FLOOR_DB + 1.0;
    let (mut ref_mean, mut src_mean, mut counted) = (0.0f64, 0.0f64, 0);
    for i in 0..BANDS {
        if silent(reference[i], source[i]) {
            continue;
        }
        ref_mean += f64::from(reference[i]);
        src_mean += f64::from(source[i]);
        counted += 1;
    }
    let offset = if counted > 0 {
        ((ref_mean - src_mean) / f64::from(counted)) as f32
    } else {
        0.0
    };
    Some(std::array::from_fn(|i| {
        if silent(reference[i], source[i]) {
            0.0
        } else {
            (reference[i] - source[i] - offset).clamp(-MAX_MATCH_DB, MAX_MATCH_DB)
        }
    }))
}

pub struct ToneMatch {
    sr: f64,
    ref_bank: [BandpassSvf; BANDS],
    src_bank: [BandpassSvf; BANDS],
    correction: [[Tdf2; BANDS]; 2],
    compensation: f32,
    q: f32,
    built_for: [f32; BANDS],
    active: [bool; BANDS],
    built: bool,
    ref_power: [f32; BANDS],
    src_power: [f32; BANDS],
    ref_count: f32,
    src_count: f32,
    /// Whether the sidechain has carried anything since activation (see the module's note).
    sidechain_heard: bool,
}

impl Default for ToneMatch {
    fn default() -> Self {
        Self {
            sr: 48_000.0,
            ref_bank: [BandpassSvf::default(); BANDS],
            src_bank: [BandpassSvf::default(); BANDS],
            correction: [[Tdf2::default(); BANDS]; 2],
            compensation: 1.0,
            q: 2.0,
            built_for: [0.0; BANDS],
            active: [false; BANDS],
            built: false,
            ref_power: [0.0; BANDS],
            src_power: [0.0; BANDS],
            ref_count: 0.0,
            src_count: 0.0,
            sidechain_heard: false,
        }
    }
}

impl ToneMatch {
    fn forget(&mut self) {
        self.ref_power = [0.0; BANDS];
        self.src_power = [0.0; BANDS];
        self.ref_count = 0.0;
        self.src_count = 0.0;
    }
}

impl Processor for ToneMatch {
    fn activate(&mut self, sample_rate: f64, _: u32) {
        let (ref_power, src_power) = (self.ref_power, self.src_power);
        let (ref_count, src_count) = (self.ref_count, self.src_count);
        *self = Self::default();
        // What was heard survives a restart, as the C++ device's does (it is the editor's to forget).
        (self.ref_power, self.src_power) = (ref_power, src_power);
        (self.ref_count, self.src_count) = (ref_count, src_count);
        self.sr = if sample_rate > 0.0 {
            sample_rate
        } else {
            48_000.0
        };
        self.q = band_q();
        for i in 0..BANDS {
            self.ref_bank[i].set(f64::from(band_hz(i)), f64::from(self.q), self.sr);
            self.src_bank[i].set(f64::from(band_hz(i)), f64::from(self.q), self.sr);
        }
        self.compensation = compensation(self.sr);
    }

    fn signal(&mut self, n: u32) {
        if n == FORGET {
            self.forget();
        }
    }

    fn process(&mut self, block: &mut Block, p: &[f64]) {
        let chans = block.channels().min(2);
        let n = block.frames();
        if chans == 0 || n == 0 {
            return;
        }
        // The correction, rebuilt only where it moved.
        for i in 0..BANDS {
            let db = applied_db(p, i) * self.compensation;
            if self.built && (db - self.built_for[i]).abs() < 0.005 {
                continue;
            }
            let c = coefficients(&peak(i, db, self.q), self.sr);
            let now_active = db.abs() >= 0.005;
            for side in &mut self.correction {
                side[i].c = c;
                // Coming back from silent, its state is however old the last curve left it.
                if now_active && !self.active[i] {
                    side[i].reset();
                }
            }
            self.active[i] = now_active;
            self.built_for[i] = db;
        }
        self.built = true;
        let learning_ref = p[LEARN_REF] as f32 > 0.5;
        let learning_src = p[LEARN_SRC] as f32 > 0.5;
        let wet = (p[MIX] as f32).clamp(0.0, 1.0);
        let dry = (1.0 - wet) * if p[DRY_MUTE] as f32 >= 0.5 { 0.0 } else { 1.0 };
        let trim = db_to_gain(p[OUTPUT] as f32);
        let mut ref_acc = [0.0f32; BANDS];
        let mut src_acc = [0.0f32; BANDS];
        if !self.sidechain_heard {
            self.sidechain_heard = (0..2).any(|c| {
                block
                    .sidechain(0, c)
                    .is_some_and(|s| s.iter().any(|v| *v != 0.0))
            });
        }
        for i in 0..n {
            let in_l = block.channel_mut(0)[i];
            let in_r = if chans > 1 {
                block.channel_mut(1)[i]
            } else {
                in_l
            };
            let mono = 0.5 * (in_l + in_r);
            if learning_src {
                for b in 0..BANDS {
                    let v = self.src_bank[b].process(mono);
                    src_acc[b] = fma(v, v, src_acc[b]);
                }
            }
            if learning_ref {
                let reference = if self.sidechain_heard {
                    let side = |c: usize| block.sidechain(0, c).map_or(0.0, |s| s[i]);
                    (side(0) + side(1)) / 2.0
                } else {
                    mono
                };
                for b in 0..BANDS {
                    let v = self.ref_bank[b].process(reference);
                    ref_acc[b] = fma(v, v, ref_acc[b]);
                }
            }
            let (mut out_l, mut out_r) = (in_l, in_r);
            for b in 0..BANDS {
                if !self.active[b] {
                    continue;
                }
                out_l = self.correction[0][b].process(out_l);
                if chans > 1 {
                    out_r = self.correction[1][b].process(out_r);
                }
            }
            block.channel_mut(0)[i] = fma(in_l, dry, out_l * wet) * trim;
            if chans > 1 {
                block.channel_mut(1)[i] = fma(in_r, dry, out_r * wet) * trim;
            }
        }
        if learning_ref {
            for b in 0..BANDS {
                self.ref_power[b] += ref_acc[b];
            }
            self.ref_count += n as f32;
        }
        if learning_src {
            for b in 0..BANDS {
                self.src_power[b] += src_acc[b];
            }
            self.src_count += n as f32;
        }
        for b in 0..BANDS {
            block.set_meter(REF_SLOT + b, heard_db(self.ref_power[b], self.ref_count));
            block.set_meter(SRC_SLOT + b, heard_db(self.src_power[b], self.src_count));
        }
        block.set_meter(REF_COUNT_SLOT, self.ref_count);
        block.set_meter(SRC_COUNT_SLOT, self.src_count);
    }
}
