//! The formant filter (C++ `FormantDevice`): three resonant peaks at a vowel's first three
//! formants, morphing from a start vowel through a middle one to an end one (the guide's layout:
//! start anticlockwise, middle at noon, end clockwise), each peak sliding in log frequency so the
//! move sounds like a mouth changing shape. What moves the morph is the filter's vocabulary: the
//! CONTROL knob, an envelope (linked across the channels) or an LFO, by DEPTH.
//!
//! The vowels are Peterson & Barney's (1952) average adult male formants; EEE and OHH are
//! diphthongs, taken at their onset. The order is the guide's own and append-only.
//!
//! Class B in its envelope source only: the follower is
//! the textbook one; the band passes and the rest
//! are our own C++ arithmetic (class A).

use zonus_device_sdk::{Block, DeviceDef, ParamSpec, Processor};
use zonus_dsp::contract::mul_add as fma;

use crate::bandpass::{BandpassSvf, bandpass_response};
use crate::compressor::gain_to_db;
use crate::db::db_to_gain;
use crate::dynamics::detector::{self, Detector};
use crate::dynamics::envelope::Envelope;
use crate::filter::{SOURCES, Source, source_of};

pub mod editor;

pub const FORMANTS: usize = 3;

/// A vowel: the guide's label, the word it names, and F1, F2, F3 in Hz.
pub struct Vowel {
    pub name: &'static str,
    pub like: &'static str,
    pub hz: [f32; FORMANTS],
}

pub const VOWELS: [Vowel; 10] = [
    Vowel {
        name: "AAA",
        like: "as in Bat",
        hz: [660.0, 1720.0, 2410.0],
    },
    Vowel {
        name: "EEE",
        like: "as in Bait",
        hz: [400.0, 2100.0, 2600.0],
    },
    Vowel {
        name: "III",
        like: "as in Beet",
        hz: [270.0, 2290.0, 3010.0],
    },
    Vowel {
        name: "OHH",
        like: "as in Boat",
        hz: [450.0, 900.0, 2300.0],
    },
    Vowel {
        name: "OOO",
        like: "as in Boot",
        hz: [300.0, 870.0, 2240.0],
    },
    Vowel {
        name: "EHH",
        like: "as in Bet",
        hz: [530.0, 1840.0, 2480.0],
    },
    Vowel {
        name: "AHH",
        like: "as in Bot",
        hz: [730.0, 1090.0, 2440.0],
    },
    Vowel {
        name: "AWW",
        like: "as in Bought",
        hz: [570.0, 840.0, 2410.0],
    },
    Vowel {
        name: "UHH",
        like: "as in But",
        hz: [640.0, 1190.0, 2390.0],
    },
    Vowel {
        name: "ERR",
        like: "as in Bert",
        hz: [490.0, 1350.0, 1690.0],
    },
];

/// The choice labels: the name, two spaces, the word.
pub const VOWEL_NAMES: [&str; 10] = [
    "AAA  as in Bat",
    "EEE  as in Bait",
    "III  as in Beet",
    "OHH  as in Boat",
    "OOO  as in Boot",
    "EHH  as in Bet",
    "AHH  as in Bot",
    "AWW  as in Bought",
    "UHH  as in But",
    "ERR  as in Bert",
];

/// A generic falloff: amplitudes vary more between speakers than between vowels.
pub const FORMANT_DB: [f32; FORMANTS] = [0.0, -8.0, -14.0];

pub const SOURCE: usize = 0;
pub const V1: usize = 1;
pub const V2: usize = 2;
pub const V3: usize = 3;
pub const CONTROL: usize = 4;
pub const RESO: usize = 5;
pub const DEPTH: usize = 6;
pub const SENS: usize = 7;
pub const ATTACK: usize = 8;
pub const RELEASE: usize = 9;
pub const RATE: usize = 10;
pub const MIX: usize = 11;
pub const OUTPUT: usize = 12;
pub const SC_FREQ: usize = 13;
pub const SC_LISTEN: usize = 14;
pub const SC_EXT: usize = 15;
pub const DRY_MUTE: usize = 16;

/// The metering slot: where the morph is now, 0..1.
pub const MORPH_SLOT: usize = 0;

const SIDECHAIN: [ParamSpec; 3] = detector::params();

static PARAMS: [ParamSpec; 17] = [
    ParamSpec::choice("source", "Sweep", &SOURCES, 0),
    ParamSpec::choice("v1", "Start Vowel", &VOWEL_NAMES, 0),
    ParamSpec::choice("v2", "Middle Vowel", &VOWEL_NAMES, 5),
    ParamSpec::choice("v3", "End Vowel", &VOWEL_NAMES, 4),
    ParamSpec::float("control", "Control", 0.0, 1.0, 0.5).with_step(0.001),
    ParamSpec::float("reso", "Resonance", 0.0, 1.0, 0.5).with_step(0.001),
    ParamSpec::float("depth", "Depth", 0.0, 1.0, 0.5).with_step(0.001),
    ParamSpec::float("sens", "Sensitivity", -48.0, 0.0, -24.0)
        .with_step(0.1)
        .with_unit("dB"),
    ParamSpec::float("attack", "Attack", 0.1, 200.0, 8.0)
        .with_step(0.01)
        .with_skew(0.4)
        .with_unit("ms"),
    ParamSpec::float("release", "Release", 5.0, 1000.0, 120.0)
        .with_step(0.1)
        .with_skew(0.4)
        .with_unit("ms"),
    ParamSpec::float("rate", "Rate", 0.02, 12.0, 0.6)
        .with_skew(0.35)
        .with_unit("Hz"),
    ParamSpec::float("mix", "Mix", 0.0, 1.0, 1.0).with_step(0.001),
    ParamSpec::float("output", "Output", -24.0, 12.0, 0.0)
        .with_step(0.1)
        .with_unit("dB"),
    SIDECHAIN[0],
    SIDECHAIN[1],
    SIDECHAIN[2],
    ParamSpec::bool("drymute", "Mute Dry", false),
];

pub static DEF: DeviceDef = DeviceDef {
    id: "formant",
    name: "Formant",
    category: "EQ",
    features: &["audio-effect", "filter", "stereo"],
    params: &PARAMS,
    presets: Some(include_str!("../../../../resources/presets/formant.json")),
    create: || Box::new(Formant::default()),
    editor: Some(&editor::EDITOR),
    sidechains: &["Sidechain"],
    sidechain_in_use: Some(|p, input| {
        input == 0 && p[SC_EXT] as f32 > 0.5 && source_of(p[SOURCE]) == Source::Envelope
    }),
    meter_slots: 1,
    ..DeviceDef::DEFAULTS
};

fn vowel_of(v: f64) -> usize {
    (v as f32 as i32).clamp(0, VOWELS.len() as i32 - 1) as usize
}

/// The start, middle and end vowels the parameters choose.
pub fn vowels(p: &[f64]) -> [usize; 3] {
    [vowel_of(p[V1]), vowel_of(p[V2]), vowel_of(p[V3])]
}

/// The Q the RESONANCE knob comes to: 2 (the peaks overlap into a wash below it) to 18 (it
/// whistles above), skewed as the filter's.
pub fn resonance_to_q(reso: f32) -> f32 {
    fma(reso.clamp(0.0, 1.0).powf(1.4), 18.0 - 2.0, 2.0)
}

/// The three peaks at morph position `t`: the first half from the start vowel to the middle one,
/// the second on to the end, each peak in log frequency.
pub fn formants_at(v: [usize; 3], t: f32) -> [f32; FORMANTS] {
    let pos = t.clamp(0.0, 1.0);
    let (from, to, u) = if pos < 0.5 {
        (&VOWELS[v[0]], &VOWELS[v[1]], pos * 2.0)
    } else {
        (&VOWELS[v[1]], &VOWELS[v[2]], (pos - 0.5) * 2.0)
    };
    std::array::from_fn(|i| {
        let lo = from.hz[i].max(20.0).ln();
        let hi = to.hz[i].max(20.0).ln();
        fma(hi - lo, u, lo).exp()
    })
}

/// The bank's response at `hz`, dB, the dry path and the output included (C++ `responseDbAt`).
pub fn response_db(p: &[f64], morph: f32, hz: f32, sr: f64) -> f32 {
    let peaks = formants_at(vowels(p), morph);
    let q = f64::from(resonance_to_q(p[RESO] as f32));
    let wet = (p[MIX] as f32).clamp(0.0, 1.0);
    let dry = (1.0 - wet) * if p[DRY_MUTE] >= 0.5 { 0.0 } else { 1.0 };
    let (mut re, mut im) = (f64::from(dry), 0.0f64);
    for i in 0..FORMANTS {
        let g = f64::from(wet * db_to_gain(FORMANT_DB[i]));
        let (r, j) = bandpass_response(f64::from(peaks[i]), q, f64::from(hz), sr);
        re += g * r;
        im += g * j;
    }
    gain_to_db(
        (re * re + im * im).sqrt() as f32 * db_to_gain(p[OUTPUT] as f32),
        -120.0,
    )
}

#[derive(Default)]
pub struct Formant {
    sr: f64,
    banks: [[BandpassSvf; FORMANTS]; 2],
    envelope: Envelope,
    detector: Detector,
    lfo_phase: f64,
    morph: f32,
}

impl Processor for Formant {
    fn activate(&mut self, sample_rate: f64, _: u32) {
        self.sr = if sample_rate > 0.0 {
            sample_rate
        } else {
            48_000.0
        };
        // One follower: the morph is linked across the channels.
        self.envelope.prepare(self.sr, 1);
        self.banks = [[BandpassSvf::default(); FORMANTS]; 2];
        self.detector.prepare(self.sr, 2);
        self.lfo_phase = 0.0;
    }

    fn prime(&mut self, p: &[f64]) {
        self.morph = (p[CONTROL] as f32).clamp(0.0, 1.0);
    }

    fn process(&mut self, block: &mut Block, p: &[f64]) {
        let chans = block.channels().min(2);
        let n = block.frames();
        if chans == 0 || n == 0 {
            return;
        }
        let at = |k: usize| p[k] as f32;
        let src = source_of(p[SOURCE]);
        let base = at(CONTROL).clamp(0.0, 1.0);
        let depth = at(DEPTH).clamp(0.0, 1.0);
        let q = f64::from(resonance_to_q(at(RESO)));
        let wet = at(MIX).clamp(0.0, 1.0);
        let dry = (1.0 - wet) * if at(DRY_MUTE) >= 0.5 { 0.0 } else { 1.0 };
        let trim = db_to_gain(at(OUTPUT));
        let v = vowels(p);
        self.detector
            .begin_block(at(SC_FREQ), at(SC_LISTEN), at(SC_EXT));
        self.envelope.set_attack_ms(at(ATTACK));
        self.envelope.set_release_ms(at(RELEASE));
        let sens_db = at(SENS);
        let lfo_inc = at(RATE) / self.sr as f32;
        // 20 ms on the morph: a jump in a resonant peak's frequency is a click.
        let smooth = (1.0 - (-1.0 / (0.020 * self.sr)).exp()) as f32;
        let gains: [f32; FORMANTS] = std::array::from_fn(|i| db_to_gain(FORMANT_DB[i]));
        for i in 0..n {
            let target = match src {
                Source::Envelope => {
                    let mut peak = 0.0f32;
                    for ch in 0..chans {
                        let side = Detector::side(block, ch, i);
                        let d = self.detector.feed(ch, block.channel_mut(ch)[i], side);
                        peak = peak.max(d.abs());
                    }
                    let env = self.envelope.process(0, peak);
                    let env_db = gain_to_db(env, -100.0);
                    let open = ((env_db + 60.0) / (sens_db + 60.0).max(1.0)).clamp(0.0, 1.0);
                    fma(depth, open, base)
                }
                Source::Lfo => {
                    let s = (self.lfo_phase * std::f64::consts::TAU).sin() as f32;
                    self.lfo_phase += f64::from(lfo_inc);
                    if self.lfo_phase >= 1.0 {
                        self.lfo_phase -= 1.0;
                    }
                    fma(depth, s, base)
                }
                Source::Manual => base,
            };
            self.morph = fma(target.clamp(0.0, 1.0) - self.morph, smooth, self.morph);
            // Coefficients every sixteenth sample, against a morph smoothed over twenty ms.
            if i & 15 == 0 {
                let peaks = formants_at(v, self.morph);
                for bank in &mut self.banks {
                    for (f, hz) in bank.iter_mut().zip(peaks) {
                        f.set(f64::from(hz), q, self.sr);
                    }
                }
            }
            for ch in 0..chans {
                let x = block.channel_mut(ch)[i];
                let mut voiced = 0.0f32;
                for (f, g) in self.banks[ch].iter_mut().zip(gains) {
                    voiced = fma(g, f.process(x), voiced);
                }
                block.channel_mut(ch)[i] = fma(x, dry, voiced * wet) * trim;
            }
        }
        block.set_meter(MORPH_SLOT, self.morph);
    }
}
