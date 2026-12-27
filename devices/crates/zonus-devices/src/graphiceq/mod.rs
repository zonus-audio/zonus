//! The graphic EQ (C++ `GraphicEqDevice`): up to ten bands at fixed frequencies, a gain each, in
//! one of nine layouts read off Fractal's Blocks Guide. The graphic layouts are rows of peaks at a
//! fixed width; the passive ones put shelves on the ends, so the outermost controls keep working
//! past their corner (a tone stack, not a row of bells). Constant Q keeps a band's width whatever
//! its gain; Variable Q narrows it as it is pushed. Bands are slots: a narrower layout uses fewer of
//! the same ten, so the ids stay put.
//!
//! Class B: the coefficients are the cookbook's,
//! the parametric EQ's (`eq::coefficients`), run in its fused filter.

use zonus_device_sdk::{Block, DeviceDef, ParamSpec, Processor};
use zonus_dsp::contract::mul_add as fma;

use crate::db::db_to_gain;
use crate::eq::{BandSettings, Shape, Tdf2, coefficients, magnitude_db};

pub mod editor;
pub mod mini;

pub const MAX_BANDS: usize = 10;
pub const MAX_GAIN_DB: f32 = 12.0;

/// One band of a layout: where it sits, its shape and what it is called (the passive ones).
#[derive(Clone, Copy, Debug)]
pub struct BandSpec {
    pub hz: f32,
    pub shape: Shape,
    pub name: &'static str,
}

/// A layout: its name, how many bands, its own band width before Master Q, and the bands.
pub struct TypeSpec {
    pub name: &'static str,
    pub count: usize,
    pub default_q: f32,
    pub bands: [BandSpec; MAX_BANDS],
}

const fn b(hz: f32, shape: Shape, name: &'static str) -> BandSpec {
    BandSpec { hz, shape, name }
}

const fn peaks<const N: usize>(hz: [f32; N]) -> [BandSpec; MAX_BANDS] {
    let mut out = [b(1000.0, Shape::Peak, ""); MAX_BANDS];
    let mut i = 0;
    while i < N {
        out[i] = b(hz[i], Shape::Peak, "");
        i += 1;
    }
    out
}

const fn passive<const N: usize>(bands: [BandSpec; N]) -> [BandSpec; MAX_BANDS] {
    let mut out = [b(1000.0, Shape::Peak, ""); MAX_BANDS];
    let mut i = 0;
    while i < N {
        out[i] = bands[i];
        i += 1;
    }
    out
}

use Shape::{HighShelf as HI, LowShelf as LO, Peak as PK};

/// The layouts. The ISO centres are written out: a generated 31.25 is a different promise from the
/// 31.5 on the hardware.
pub const TYPES: [TypeSpec; 9] = [
    TypeSpec {
        name: "10-Band Octave",
        count: 10,
        default_q: 1.41,
        bands: peaks([
            31.5, 63.0, 125.0, 250.0, 500.0, 1000.0, 2000.0, 4000.0, 8000.0, 16_000.0,
        ]),
    },
    TypeSpec {
        name: "10-Band 2/3 Oct",
        count: 10,
        default_q: 2.14,
        bands: peaks([
            100.0, 160.0, 250.0, 400.0, 640.0, 1000.0, 1600.0, 2500.0, 4000.0, 8000.0,
        ]),
    },
    TypeSpec {
        name: "8-Band",
        count: 8,
        default_q: 1.41,
        bands: peaks([80.0, 160.0, 320.0, 640.0, 1250.0, 2500.0, 5000.0, 10_000.0]),
    },
    TypeSpec {
        name: "7-Band",
        count: 7,
        default_q: 1.41,
        bands: peaks([100.0, 200.0, 400.0, 800.0, 1600.0, 3200.0, 6400.0]),
    },
    TypeSpec {
        name: "5-Band",
        count: 5,
        default_q: 0.90,
        bands: peaks([80.0, 240.0, 750.0, 2200.0, 6600.0]),
    },
    TypeSpec {
        name: "Passive 5-Band",
        count: 5,
        default_q: 0.80,
        bands: passive([
            b(80.0, LO, "LOW"),
            b(240.0, PK, "LO MID"),
            b(750.0, PK, "MID"),
            b(2200.0, PK, "HI MID"),
            b(6600.0, HI, "HIGH"),
        ]),
    },
    TypeSpec {
        name: "Passive 4-Band",
        count: 4,
        default_q: 0.80,
        bands: passive([
            b(80.0, LO, "LOW"),
            b(400.0, PK, "LO MID"),
            b(1600.0, PK, "HI MID"),
            b(6000.0, HI, "HIGH"),
        ]),
    },
    TypeSpec {
        name: "Passive 3-Band",
        count: 3,
        default_q: 0.75,
        bands: passive([
            b(100.0, LO, "LOW"),
            b(800.0, PK, "MID"),
            b(5000.0, HI, "HIGH"),
        ]),
    },
    // A console strip's three: a wider, gentler mid and shelves that reach further out.
    TypeSpec {
        name: "Passive 3-Band Console",
        count: 3,
        default_q: 0.55,
        bands: passive([
            b(100.0, LO, "LOW"),
            b(1000.0, PK, "MID"),
            b(10_000.0, HI, "HIGH"),
        ]),
    },
];

pub const TYPE_NAMES: [&str; 9] = [
    "10-Band Octave",
    "10-Band 2/3 Oct",
    "8-Band",
    "7-Band",
    "5-Band",
    "Passive 5-Band",
    "Passive 4-Band",
    "Passive 3-Band",
    "Passive 3-Band Console",
];

pub const TYPE: usize = 0;
/// Band `i`'s gain (slot `i`, whatever the layout).
pub const fn gain(i: usize) -> usize {
    1 + i
}
pub const CONSTANT_Q: usize = 11;
pub const MASTER_Q: usize = 12;
pub const OUTPUT: usize = 13;

macro_rules! band {
    ($n:literal) => {
        ParamSpec::float(
            concat!("b", $n, "gain"),
            concat!("Band ", $n),
            -MAX_GAIN_DB as f64,
            MAX_GAIN_DB as f64,
            0.0,
        )
        .with_step(0.1)
        .with_unit("dB")
    };
}

static PARAMS: [ParamSpec; 14] = [
    ParamSpec::choice("type", "Type", &TYPE_NAMES, 0),
    band!("1"),
    band!("2"),
    band!("3"),
    band!("4"),
    band!("5"),
    band!("6"),
    band!("7"),
    band!("8"),
    band!("9"),
    band!("10"),
    ParamSpec::bool("cq", "Constant Q", true),
    ParamSpec::float("mq", "Master Q", 0.25, 4.0, 1.0)
        .with_step(0.01)
        .with_skew(0.5),
    ParamSpec::float("output", "Output", -24.0, 12.0, 0.0)
        .with_step(0.1)
        .with_unit("dB"),
];

pub static DEF: DeviceDef = DeviceDef {
    id: "graphiceq",
    name: "Graphic EQ",
    category: "EQ",
    features: &["audio-effect", "equalizer", "stereo"],
    params: &PARAMS,
    presets: Some(include_str!("../../../../resources/presets/graphiceq.json")),
    create: || Box::new(GraphicEq::default()),
    editor: Some(&editor::EDITOR),
    mini_view: Some(mini::make),
    ..DeviceDef::DEFAULTS
};

pub fn type_of(p: &[f64]) -> &'static TypeSpec {
    &TYPES[(p[TYPE] as f32 as i32).clamp(0, TYPES.len() as i32 - 1) as usize]
}

/// The width band `i` ends up with: the layout's, by Master Q, and narrowed with gain in Variable Q
/// (0.4 of the width at unity to all of it at the top of the range).
pub fn effective_q(p: &[f64], i: usize) -> f32 {
    let base = type_of(p).default_q * (p[MASTER_Q] as f32).max(0.05);
    if p[CONSTANT_Q] as f32 > 0.5 {
        return base;
    }
    let amount = ((p[gain(i)] as f32).abs() / MAX_GAIN_DB).clamp(0.0, 1.0);
    base * fma(amount, 1.0 - 0.4, 0.4)
}

/// Band `i` of the current layout as the coefficients take it.
pub fn band(p: &[f64], i: usize) -> BandSettings {
    let spec = type_of(p).bands[i];
    BandSettings {
        shape: spec.shape,
        freq_hz: spec.hz,
        gain_db: p[gain(i)] as f32,
        q: effective_q(p, i),
    }
}

/// The combined response at `hz`, dB, the output included (C++ `responseDbAt`).
pub fn response_db(p: &[f64], hz: f32, sr: f64) -> f32 {
    let db: f32 = (0..type_of(p).count)
        .map(|i| magnitude_db(&band(p, i), hz, sr))
        .sum();
    db.max(-60.0) + p[OUTPUT] as f32
}

#[derive(Default)]
pub struct GraphicEq {
    sr: f64,
    filters: [[Tdf2; 2]; MAX_BANDS],
}

impl Processor for GraphicEq {
    fn activate(&mut self, sample_rate: f64, _: u32) {
        self.sr = if sample_rate > 0.0 {
            sample_rate
        } else {
            48_000.0
        };
        self.filters = [[Tdf2::default(); 2]; MAX_BANDS];
    }

    fn process(&mut self, block: &mut Block, p: &[f64]) {
        let chans = block.channels().min(2);
        if chans == 0 || block.frames() == 0 {
            return;
        }
        let used = type_of(p).count;
        for i in 0..MAX_BANDS {
            // A band the layout does not use, or one at unity, is skipped outright: a do-nothing
            // filter is rounding for no change.
            if i >= used || (p[gain(i)] as f32).abs() <= 0.01 {
                continue;
            }
            let c = coefficients(&band(p, i), self.sr);
            for ch in 0..chans {
                let f = &mut self.filters[i][ch];
                f.c = c;
                for s in block.channel_mut(ch) {
                    *s = f.process(*s);
                }
            }
        }
        let out = p[OUTPUT] as f32;
        if out.abs() > 0.001 {
            let g = db_to_gain(out);
            block.each_channel(|c| c.iter_mut().for_each(|s| *s *= g));
        }
    }
}
