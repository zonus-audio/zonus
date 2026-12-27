//! The Tone Generator (C++ `ToneDevice`): a known signal, to find out what an unknown one is doing.
//! It ignores its input and writes a sine, a square, white or pink noise to every channel, one
//! level ramp over all of it. The sine and the square can sweep: geometric, ping-pong between the
//! bounds a span of octaves either side of the frequency gives, so no pass ends in a jump.
//!
//! Level means RMS across the waveforms: each is scaled to carry a sine's RMS at the level, so the
//! sine's peak is the setting and the noises' peaks go above it (the editor warns where they clip).
//! The square is naive, its harmonics folding past Nyquist, as in C++.
//!
//! Class A with one exception it shares with the doubler:
//! the noises come from a generator seeded by the clock (the published algorithm of
//! `java.util.Random`), so no two instances agree.

use zonus_device_sdk::{Block, DeviceDef, ParamSpec, Processor};
use zonus_dsp::Lcg48;
use zonus_dsp::contract::mul_add as fma;

use crate::delay::Ramp;

pub mod editor;

pub const FREQ: usize = 0;
pub const LEVEL: usize = 1;
pub const WAVE: usize = 2;
pub const ON: usize = 3;
pub const SWEEP: usize = 4;
pub const SPAN: usize = 5;
pub const RATE: usize = 6;

/// The metering slot: the frequency coming out now (the swept one while sweeping).
pub const HZ_SLOT: usize = 0;

pub const MIN_HZ: f32 = 20.0;
pub const MAX_HZ: f32 = 20_000.0;

pub const WAVE_LABELS: [&str; 4] = ["Sine", "Square", "White", "Pink"];

/// How long the output takes to reach a new level.
const RAMP_SECONDS: f64 = 0.05;

/// Peak to RMS of each waveform at unit RMS; the pink one is measured (C++ `kPinkCrest`).
const SINE_CREST: f32 = std::f32::consts::SQRT_2;
const SQUARE_CREST: f32 = 1.0;
const WHITE_CREST: f32 = 1.732_050_8;
const PINK_CREST: f32 = 4.53;
/// The RMS of Kellett's pink filter driven by uniform white in [-1, 1], measured.
const PINK_RAW_RMS: f32 = 1.7168;

static PARAMS: [ParamSpec; 7] = [
    ParamSpec::float("freq", "Frequency", 20.0, 20_000.0, 110.0)
        .with_skew_centre(632.455_532_033_675_9)
        .with_unit("Hz"),
    ParamSpec::float("level", "Level", -60.0, 0.0, -30.0)
        .with_step(0.1)
        .with_unit("dB"),
    ParamSpec::choice("wave", "Waveform", &WAVE_LABELS, 0),
    ParamSpec::bool("on", "Output", true),
    ParamSpec::bool("sweep", "Sweep", false),
    ParamSpec::float("span", "Sweep Span", 0.1, 4.0, 1.0)
        .with_step(0.01)
        .with_unit("oct"),
    ParamSpec::float("rate", "Sweep Rate", 0.5, 60.0, 8.0)
        .with_step(0.1)
        .with_skew(0.4)
        .with_unit("s"),
];

pub static DEF: DeviceDef = DeviceDef {
    id: "tone",
    name: "Tone Generator",
    category: "Metering",
    features: &["analyzer", "stereo"],
    params: &PARAMS,
    presets: Some(include_str!("../../../../resources/presets/tone.json")),
    create: || Box::new(Tone::default()),
    editor: Some(&editor::EDITOR),
    meter_slots: 1,
    ..DeviceDef::DEFAULTS
};

/// The signals on offer, in the parameter's choice order.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Wave {
    Sine,
    Square,
    White,
    Pink,
}

impl Wave {
    pub fn of(p: &[f64]) -> Wave {
        match (p[WAVE] as f32 as i32).clamp(0, 3) {
            0 => Wave::Sine,
            1 => Wave::Square,
            2 => Wave::White,
            _ => Wave::Pink,
        }
    }

    /// Whether it has a frequency at all; noise does not.
    pub fn periodic(self) -> bool {
        matches!(self, Wave::Sine | Wave::Square)
    }
}

/// Where a ping-pong sweep sits at `phase` (0..2: up over the first half, down over the second),
/// geometric between the bounds.
pub fn sweep_hz(low: f32, high: f32, phase: f32) -> f32 {
    let low = low.clamp(MIN_HZ, MAX_HZ);
    let high = high.clamp(low, MAX_HZ);
    let t = phase.max(0.0) % 2.0;
    let up = if t <= 1.0 { t } else { 2.0 - t };
    low * (high / low).powf(up)
}

/// The bounds a sweep of `span` octaves either side of `centre` covers, within the range.
pub fn sweep_bounds(centre: f32, span: f32) -> (f32, f32) {
    let half = 2.0f32.powf(span.max(0.0));
    let low = (centre / half).clamp(MIN_HZ, MAX_HZ);
    let mut high = (centre * half).clamp(MIN_HZ, MAX_HZ);
    if high <= low * 1.0001 {
        high = MAX_HZ.min(low * 1.0001);
    }
    (low, high)
}

/// The amplitude a waveform needs to carry the RMS of a sine of amplitude 1.
pub fn rms_match_gain(w: Wave) -> f32 {
    match w {
        Wave::Sine => 1.0,
        Wave::Square => std::f32::consts::SQRT_2 * 0.5,
        Wave::White => 1.5f32.sqrt(),
        Wave::Pink => (1.0 / std::f32::consts::SQRT_2) / PINK_RAW_RMS,
    }
}

/// The highest level, dBFS, at which this waveform's peaks still fit inside full scale.
pub fn peak_headroom_db(w: Wave) -> f32 {
    let crest = match w {
        Wave::Sine => SINE_CREST,
        Wave::Square => SQUARE_CREST,
        Wave::White => WHITE_CREST,
        Wave::Pink => PINK_CREST,
    };
    crate::compressor::gain_to_db(SINE_CREST / crest, -100.0)
}

/// Whether the level and waveform clip.
pub fn will_clip(p: &[f64]) -> bool {
    p[LEVEL] as f32 > peak_headroom_db(Wave::of(p))
}

/// Whether a sweep runs: switched on, on a waveform with a frequency.
pub fn sweeping(p: &[f64]) -> bool {
    p[SWEEP] as f32 > 0.5 && Wave::of(p).periodic()
}

/// A level in dB as a gain, silent at the bottom.
fn level_gain(db: f32) -> f32 {
    if db > -60.0 {
        10.0f32.powf(db * 0.05)
    } else {
        0.0
    }
}

/// An open string in standard tuning.
#[derive(Clone, Copy, Debug)]
pub struct OpenString {
    pub name: &'static str,
    pub hz: f32,
}

/// The six open strings, low to high: the ruler's marks and the hint's candidates.
pub const GUITAR_STRINGS: [OpenString; 6] = [
    OpenString {
        name: "E2",
        hz: 82.41,
    },
    OpenString {
        name: "A2",
        hz: 110.00,
    },
    OpenString {
        name: "D3",
        hz: 146.83,
    },
    OpenString {
        name: "G3",
        hz: 196.00,
    },
    OpenString {
        name: "B3",
        hz: 246.94,
    },
    OpenString {
        name: "E4",
        hz: 329.63,
    },
];

/// How far from an exact harmonic still counts as one, cents.
pub const HARMONIC_TOLERANCE: f32 = 25.0;
pub const MAX_HARMONIC: i32 = 6;
pub const HARMONIC_CEILING_HZ: f32 = 800.0;

/// "3× A2" when `hz` is near a harmonic of an open string, "open A2" at its fundamental, `None`
/// when it is near none (C++ `harmonicHint`).
pub fn harmonic_hint(hz: f32) -> Option<String> {
    if hz <= 0.0 || hz > HARMONIC_CEILING_HZ {
        return None;
    }
    let mut best: Option<(&str, i32)> = None;
    let mut best_cents = HARMONIC_TOLERANCE;
    for s in &GUITAR_STRINGS {
        for n in 1..=MAX_HARMONIC {
            let harmonic = s.hz * n as f32;
            if harmonic > HARMONIC_CEILING_HZ {
                break;
            }
            let cents = (1200.0 * (hz / harmonic).log2()).abs();
            if cents < best_cents {
                best_cents = cents;
                best = Some((s.name, n));
            }
        }
    }
    best.map(|(name, n)| {
        if n == 1 {
            format!("open {name}")
        } else {
            format!("{n}\u{00D7} {name}")
        }
    })
}

pub struct Tone {
    sr: f64,
    phase: f64,
    /// 0..2, ping-pong.
    sweep_phase: f64,
    pink: [f32; 3],
    rng: Lcg48,
    ramp: Ramp,
}

impl Default for Tone {
    fn default() -> Self {
        Self::with_rng(Lcg48::seeded_by_clock())
    }
}

impl Tone {
    /// A generator whose noise starts from `seed`: what a test needs to hear the same noise twice.
    pub fn with_seed(seed: i64) -> Self {
        Self::with_rng(Lcg48::new(seed))
    }

    fn with_rng(rng: Lcg48) -> Self {
        Self {
            sr: 0.0,
            phase: 0.0,
            sweep_phase: 0.0,
            pink: [0.0; 3],
            rng,
            ramp: Ramp::default(),
        }
    }

    fn next_sample(&mut self, w: Wave, hz: f32) -> f32 {
        use std::f64::consts::{PI, TAU};
        if w.periodic() {
            self.phase += TAU * f64::from(hz) / self.sr;
            if self.phase >= TAU {
                self.phase -= TAU;
            }
            return match w {
                Wave::Sine => self.phase.sin() as f32,
                _ if self.phase < PI => 1.0,
                _ => -1.0,
            };
        }
        let white = self.rng.next_float() * 2.0 - 1.0;
        if w == Wave::White {
            return white;
        }
        // Paul Kellett's economy pink filter: three one-poles summed.
        let [p0, p1, p2] = &mut self.pink;
        *p0 = fma(0.99765, *p0, white * 0.099_046);
        *p1 = fma(0.963, *p1, white * 0.296_516_4);
        *p2 = fma(0.57, *p2, white * 1.052_691_3);
        fma(white, 0.1848, *p0 + *p1 + *p2)
    }
}

impl Processor for Tone {
    fn activate(&mut self, sample_rate: f64, _max_frames: u32) {
        self.sr = sample_rate;
        self.phase = 0.0;
        self.sweep_phase = 0.0;
        self.pink = [0.0; 3];
        self.ramp.reset(sample_rate, RAMP_SECONDS);
        // Always fade in, never arrive mid-signal.
        self.ramp.set_now(0.0);
    }

    fn process(&mut self, block: &mut Block, p: &[f64]) {
        let n = block.frames();
        let chans = block.channels();
        // A generator replaces its input.
        block.each_channel(|c| c.fill(0.0));
        if self.sr <= 0.0 || n == 0 || chans == 0 {
            return;
        }
        let w = Wave::of(p);
        let on = p[ON] as f32 > 0.5;
        let amplitude = level_gain(p[LEVEL] as f32) * rms_match_gain(w);
        self.ramp.set_target(if on { amplitude } else { 0.0 });

        let sweeping = p[SWEEP] as f32 > 0.5 && w.periodic();
        let centre = p[FREQ] as f32;
        let (mut low, mut high) = (centre, centre);
        let mut step = 0.0;
        if sweeping {
            (low, high) = sweep_bounds(centre, p[SPAN] as f32);
            // `rate` is seconds for one pass; there and back is two.
            step = 1.0 / (f64::from(p[RATE] as f32).max(0.01) * self.sr);
        } else {
            self.sweep_phase = 0.0;
        }

        let mut last = centre;
        for i in 0..n {
            if sweeping {
                self.sweep_phase += step;
                if self.sweep_phase >= 2.0 {
                    self.sweep_phase -= 2.0;
                }
                last = sweep_hz(low, high, self.sweep_phase as f32);
            }
            let x = self.next_sample(w, last);
            block.channel_mut(0)[i] = x * self.ramp.next_value();
        }
        // Mono source, the same signal to every channel.
        for c in 1..chans {
            for i in 0..n {
                let x = block.channel_mut(0)[i];
                block.channel_mut(c)[i] = x;
            }
        }
        block.set_meter(HZ_SLOT, if sweeping { last } else { centre });
    }
}
