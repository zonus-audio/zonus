//! The speaker cabinet (C++ `CabDevice`): a synthesised impulse response, run as the filter chain
//! it is rather than convolved, so it has no latency and follows a knob at once. The driver first,
//! a fourth-order high pass at RESONANCE and a fourth-order low pass at TOP with the chosen
//! speaker's two voiced breakup peaks; then two microphones, each a real delay (distance over the
//! speed of sound, so two at different distances comb at c / 2d), a low pass walking from the dust
//! cap to the cone's edge (POSITION), a proximity shelf that fades with distance, the microphone's
//! presence peak and its own bass roll-off, and its LEVEL (the second one's POLARITY). No file is
//! loaded: a user IR is the IR player's job, and the state is the parameters alone, as in C++.
//!
//! Class B by the rule: its biquads' coefficients
//! are the published cookbook / bilinear-transform formulas designed in `f32` as the parametric EQ
//! holds them (`eq::coefficients`, `eq::pass`), run in the EQ's fused transposed direct form
//! (`eq::Tdf2`). The delay, the gains and the mix are the C++ arithmetic, its multiply-adds fused
//! as clang fuses them.

use zonus_device_sdk::{Block, DeviceDef, ParamSpec, Processor};
use zonus_dsp::biquad::Coefficients;
use zonus_dsp::contract::mul_add as fma;

use crate::db::db_to_gain;
use crate::eq::{BandSettings, Pass, Shape, Tdf2, coefficients, pass};
use crate::speaker_load::{Complex, SpeakerLoad};

pub mod editor;
pub mod voices;

use voices::{MIC_NAMES, MicVoice, SPEAKER_NAMES, SpeakerVoice, mic_voice, speaker_voice};

pub const RES: usize = 0;
pub const TOP: usize = 1;
pub const SPK: usize = 2;
/// Microphone `m`'s parameters: its type, position, distance and level.
pub const fn mic(m: usize) -> usize {
    3 + m * 4
}
pub const fn pos(m: usize) -> usize {
    4 + m * 4
}
pub const fn dist(m: usize) -> usize {
    5 + m * 4
}
pub const fn lvl(m: usize) -> usize {
    6 + m * 4
}
pub const INV: usize = 11;
pub const OUTPUT: usize = 12;

pub const NUM_MICS: usize = 2;
/// m/s, and the reason distance is a delay.
pub const SPEED_OF_SOUND: f32 = 343.0;

/// Where the top end sits as the microphone walks from the dust cap to the cone's edge.
const AXIS_ON_CAP: f32 = 6000.0;
const AXIS_AT_EDGE: f32 = 1500.0;
/// Proximity: several dB within a few centimetres (a twelve-inch cone that close is a plane, not a
/// point), fading over 25 cm.
const PROXIMITY_MAX_DB: f32 = 7.0;
const PROXIMITY_HZ: f32 = 160.0;
const PROXIMITY_RANGE_CM: f32 = 25.0;

static PARAMS: [ParamSpec; 13] = [
    ParamSpec::float("res", "Resonance", 55.0, 145.0, 85.0).with_step(1.0),
    ParamSpec::float("top", "Top", 2500.0, 8000.0, 5000.0)
        .with_step(10.0)
        .with_skew(0.5),
    ParamSpec::choice("spk", "Speaker", &SPEAKER_NAMES, 0),
    ParamSpec::choice("mic1", "Mic 1", &MIC_NAMES, 0),
    ParamSpec::float("pos1", "Mic 1 Position", 0.0, 1.0, 0.25).with_step(0.01),
    ParamSpec::float("dist1", "Mic 1 Distance", 1.0, 100.0, 3.0)
        .with_step(0.5)
        .with_skew(0.5),
    ParamSpec::float("lvl1", "Mic 1 Level", -60.0, 6.0, 0.0).with_step(0.1),
    ParamSpec::choice("mic2", "Mic 2", &MIC_NAMES, 2),
    ParamSpec::float("pos2", "Mic 2 Position", 0.0, 1.0, 0.7).with_step(0.01),
    ParamSpec::float("dist2", "Mic 2 Distance", 1.0, 100.0, 20.0)
        .with_step(0.5)
        .with_skew(0.5),
    ParamSpec::float("lvl2", "Mic 2 Level", -60.0, 6.0, -60.0).with_step(0.1),
    ParamSpec::bool("inv", "Mic 2 Polarity", false),
    ParamSpec::float("output", "Output", -24.0, 24.0, 0.0).with_step(0.1),
];

pub static DEF: DeviceDef = DeviceDef {
    id: "cab",
    name: "Cab",
    category: "Colour",
    features: &["audio-effect", "distortion", "stereo"],
    params: &PARAMS,
    presets: Some(include_str!("../../../../resources/presets/cab.json")),
    create: || Box::new(Cab::default()),
    editor: Some(&editor::EDITOR),
    ..DeviceDef::DEFAULTS
};

/// The chosen driver (C++ `speakerVoice`).
pub fn speaker_of(p: &[f64]) -> &'static SpeakerVoice {
    speaker_voice(p[SPK] as f32 as i32)
}

/// Microphone `m`'s type (C++ `micVoice`).
pub fn mic_of(p: &[f64], m: usize) -> &'static MicVoice {
    mic_voice(p[mic(m)] as f32 as i32)
}

/// The low pass's corner for a position from cap (0) to edge (1): `jmap`, fused as clang fuses it.
pub fn axis_hz(position: f32) -> f32 {
    fma(
        position.clamp(0.0, 1.0),
        AXIS_AT_EDGE - AXIS_ON_CAP,
        AXIS_ON_CAP,
    )
}

/// The proximity lift at `cm` before the microphone's own multiplier, dB.
pub fn proximity_db(cm: f32) -> f32 {
    PROXIMITY_MAX_DB * (-cm / PROXIMITY_RANGE_CM).exp()
}

/// The speaker this cabinet presents, so the editor can draw its impedance (C++ `speaker`): the
/// cabinet sets where it resonates, the driver how hard and how sharply, and its coil.
pub fn speaker_load(p: &[f64]) -> SpeakerLoad {
    let v = speaker_of(p);
    SpeakerLoad {
        fs: f64::from(p[RES] as f32),
        re: v.re,
        peak: v.impedance_peak,
        qms: v.impedance_q,
        ..SpeakerLoad::default()
    }
}

/// Every coefficient the chain runs at `sr` for the parameters `p` (C++ `updateCoefficients`).
#[derive(Clone, Copy, Debug, Default)]
pub struct Design {
    /// The driver: two high passes, two low passes, two breakup peaks, in that order.
    pub driver: [Coefficients; 6],
    /// Each microphone's axis low pass, proximity shelf, presence peak and band high pass.
    pub mics: [[Coefficients; 4]; NUM_MICS],
    pub delay_samples: [f32; NUM_MICS],
    pub gains: [f32; NUM_MICS],
    pub out_gain: f32,
}

fn peak(sr: f64, hz: f64, q: f64, db: f64) -> Coefficients {
    coefficients(
        &BandSettings {
            shape: Shape::Peak,
            freq_hz: hz as f32,
            gain_db: db as f32,
            q: q as f32,
        },
        sr,
    )
}

impl Design {
    /// `max_delay` is the delay line's length; the delay is held two samples inside it.
    pub fn new(p: &[f64], sr: f64, max_delay: usize) -> Self {
        let at = |k: usize| p[k] as f32;
        let low_f = at(RES).clamp(20.0, 400.0);
        let top_f = f64::from(at(TOP)).clamp(1000.0, sr * 0.45) as f32;
        let v = speaker_of(p);
        let breakup = |i: usize| {
            let b = v.breakup[i];
            peak(sr, b.hz.min(sr * 0.4), b.q, b.db)
        };
        let driver = [
            pass(Pass::High, sr, low_f, 0.54),
            pass(Pass::High, sr, low_f, 1.31),
            pass(Pass::Low, sr, top_f, 0.54),
            pass(Pass::Low, sr, top_f, 1.31),
            breakup(0),
            breakup(1),
        ];
        let mut d = Self {
            driver,
            out_gain: db_to_gain(at(OUTPUT)),
            ..Self::default()
        };
        for m in 0..NUM_MICS {
            let (position, cm) = (at(pos(m)), at(dist(m)));
            let mv = mic_of(p, m);
            let axis = f64::from(axis_hz(position)).min(sr * 0.45) as f32;
            d.mics[m] = [
                pass(Pass::Low, sr, axis, 0.7),
                coefficients(
                    &BandSettings {
                        shape: Shape::LowShelf,
                        freq_hz: PROXIMITY_HZ,
                        gain_db: proximity_db(cm) * mv.proximity as f32,
                        q: 0.7,
                    },
                    sr,
                ),
                peak(
                    sr,
                    mv.presence_hz.min(sr * 0.4),
                    mv.presence_q,
                    mv.presence_db,
                ),
                pass(Pass::High, sr, mv.low_hz.clamp(10.0, 400.0) as f32, 0.7),
            ];
            let samples = (sr * (f64::from(cm) * 0.01) / f64::from(SPEED_OF_SOUND)) as f32;
            d.delay_samples[m] = samples.clamp(0.0, max_delay as f32 - 2.0);
            let mut g = db_to_gain(at(lvl(m)));
            if m == 1 && at(INV) > 0.5 {
                g = -g;
            }
            d.gains[m] = g;
        }
        d
    }
}

/// The chain's magnitude at `hz`, dB, at `sr` (C++ `responseDb`): the driver's magnitude times the
/// two microphones summed as complex values, each delayed by its distance, so the comb shows.
pub fn response_db(p: &[f64], sr: f64, hz: f64) -> f32 {
    let d = Design::new(p, sr, usize::MAX);
    let driver: f64 = d.driver.iter().map(|c| c.magnitude(sr, hz)).product();
    let w = std::f64::consts::TAU * hz;
    let mut mix = Complex::new(0.0, 0.0);
    for m in 0..NUM_MICS {
        let mut mag: f64 = d.mics[m].iter().map(|c| c.magnitude(sr, hz)).product();
        mag *= f64::from(d.gains[m]);
        let t = -w * (f64::from(p[dist(m)] as f32) * 0.01) / f64::from(SPEED_OF_SOUND);
        mix = mix + Complex::new(mag * t.cos(), mag * t.sin());
    }
    (20.0 * (driver * mix.abs()).max(1.0e-6).log10() + f64::from(p[OUTPUT] as f32)) as f32
}

#[derive(Clone, Debug, Default)]
struct Mic {
    filters: [Tdf2; 4],
    line: Vec<f32>,
    write: usize,
}

#[derive(Clone, Debug, Default)]
struct Channel {
    driver: [Tdf2; 6],
    mics: [Mic; NUM_MICS],
}

pub struct Cab {
    sr: f64,
    channels: usize,
    chans: [Channel; 2],
    max_delay: usize,
}

impl Default for Cab {
    fn default() -> Self {
        Self {
            sr: 48_000.0,
            channels: 2,
            chans: Default::default(),
            max_delay: 0,
        }
    }
}

impl Cab {
    fn install(&mut self, d: &Design) {
        for c in &mut self.chans {
            for (f, k) in c.driver.iter_mut().zip(&d.driver) {
                f.c = *k;
            }
            for (mic, ks) in c.mics.iter_mut().zip(&d.mics) {
                for (f, k) in mic.filters.iter_mut().zip(ks) {
                    f.c = *k;
                }
            }
        }
    }

    /// Channel `ch` of a block through the chain, in place.
    fn run_channel(&mut self, ch: usize, io: &mut [f32], d: &Design) {
        let c = &mut self.chans[ch.min(1)];
        for x in io.iter_mut() {
            // The driver first: everything the microphones hear has been through it.
            let mut v = *x;
            for f in &mut c.driver {
                v = f.process(v);
            }
            let mut sum = 0.0f32;
            for (m, mic) in c.mics.iter_mut().enumerate() {
                // Distance is a delay, and the delay between the two microphones is the comb.
                let size = mic.line.len();
                mic.line[mic.write] = v;
                let read_at = (mic.write as f32 - d.delay_samples[m]) + size as f32;
                let i0 = read_at as i32 as usize % size;
                let i1 = (i0 + 1) % size;
                let frac = read_at - read_at.floor();
                let delayed = fma(mic.line[i0], 1.0 - frac, mic.line[i1] * frac);
                mic.write = (mic.write + 1) % size;
                let mut w = delayed;
                for f in &mut mic.filters {
                    w = f.process(w);
                }
                sum = fma(w, d.gains[m], sum);
            }
            *x = sum * d.out_gain;
        }
    }

    /// One block of `channels` through the cabinet: what `process` does with a host's block, for
    /// the tests to drive without one.
    pub fn render(&mut self, channels: &mut [Vec<f32>], p: &[f64]) {
        let d = Design::new(p, self.sr, self.max_delay);
        self.install(&d);
        for (ch, io) in channels.iter_mut().enumerate().take(self.channels) {
            self.run_channel(ch, io, &d);
        }
    }
}

impl Processor for Cab {
    fn configure(&mut self, main_channels: usize) {
        self.channels = main_channels.max(1);
    }

    fn activate(&mut self, sample_rate: f64, _: u32) {
        self.sr = if sample_rate > 0.0 {
            sample_rate
        } else {
            48_000.0
        };
        // A metre of air is under three milliseconds: the line holds the whole range plus
        // rounding, once, so nothing allocates while a knob moves.
        self.max_delay = (self.sr / f64::from(SPEED_OF_SOUND)).ceil() as usize + 8;
        for c in &mut self.chans {
            for f in &mut c.driver {
                f.reset();
            }
            for m in &mut c.mics {
                for f in &mut m.filters {
                    f.reset();
                }
                m.line = vec![0.0; self.max_delay];
                m.write = 0;
            }
        }
    }

    fn process(&mut self, block: &mut Block, p: &[f64]) {
        let channels = block.channels().min(self.channels);
        if channels == 0 || block.frames() == 0 || self.max_delay == 0 {
            return;
        }
        // The gains follow the level knobs every block, and so (cheaply) do the filters.
        let d = Design::new(p, self.sr, self.max_delay);
        self.install(&d);
        let mut ch = 0;
        block.each_channel(|io| {
            if ch < channels {
                self.run_channel(ch, io, &d);
            }
            ch += 1;
        });
    }
}
