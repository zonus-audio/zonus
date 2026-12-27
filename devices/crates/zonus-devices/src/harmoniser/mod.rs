//! The harmoniser (C++ `HarmoniserDevice`): up to four shifted voices under the dry, each with its
//! level and pan, at intervals that are fixed (semitones, chords too) or diatonic (scale steps in a
//! key, counted from the note the pitch tracker heard). VOICES says how many sound; one beyond it is
//! not processed and starts clean when it is added. Below `SURE_CLARITY` the tracker is guessing,
//! so diatonic voices harmonise the last note it was sure of. Dry and wet are aligned as in the
//! detune (`detune`).
//!
//! Class B: the engine is `zonus-stretch`, and the
//! tracker (`pitch_tracker`) is class B too.

use zonus_device_sdk::{Block, DeviceDef, ParamSpec, Processor};
use zonus_dsp::contract::{mul_add as fma, mul_add_f64};

use crate::db::db_to_gain;
use crate::pitch_tracker::PitchTracker;
use crate::shifters::{Voices, dry_coeff, quality_for, quality_param};

pub mod editor;
pub mod panel;

pub const MODE: usize = 0;
pub const V1: usize = 1;
pub const V2: usize = 2;
pub const KEY: usize = 3;
pub const SCALE: usize = 4;
pub const LVL1: usize = 5;
pub const LVL2: usize = 6;
pub const MIX: usize = 7;
pub const QUALITY: usize = 8;
pub const OUTPUT: usize = 9;
pub const VOICES: usize = 10;
pub const V3: usize = 11;
pub const V4: usize = 12;
pub const LVL3: usize = 13;
pub const LVL4: usize = 14;
pub const PAN1: usize = 15;
pub const DRYMUTE: usize = 19;

/// The most voices it has; `VOICES` says how many sound.
pub const MAX_VOICES: usize = 4;
/// Each voice's setting, level and pan, by voice.
pub const STEPS: [usize; MAX_VOICES] = [V1, V2, V3, V4];
pub const LEVELS: [usize; MAX_VOICES] = [LVL1, LVL2, LVL3, LVL4];
pub const PANS: [usize; MAX_VOICES] = [PAN1, PAN1 + 1, PAN1 + 2, PAN1 + 3];

/// How sure the tracker has to be before diatonic believes its note; the editor says "heard" by it.
pub const SURE_CLARITY: f32 = 0.85;

/// The metering slots: what the tracker hears and how sure it is, then each voice's interval in use.
pub const HZ_SLOT: usize = 0;
pub const CLARITY_SLOT: usize = 1;
pub const INTERVAL_SLOT: usize = 2;

pub static MODE_LABELS: [&str; 2] = ["Fixed", "Diatonic"];
pub static KEY_LABELS: [&str; 12] = [
    "C", "C#", "D", "D#", "E", "F", "F#", "G", "G#", "A", "A#", "B",
];
pub static SCALE_LABELS: [&str; 2] = ["Major", "Minor"];

const fn voice(key: &'static str, name: &'static str, default: f64) -> ParamSpec {
    ParamSpec::float(key, name, -24.0, 24.0, default).with_step(1.0)
}

const fn level(key: &'static str, name: &'static str, default: f64) -> ParamSpec {
    ParamSpec::float(key, name, -60.0, 6.0, default)
        .with_step(0.1)
        .with_unit("dB")
}

const fn pan(key: &'static str, name: &'static str) -> ParamSpec {
    ParamSpec::float(key, name, -1.0, 1.0, 0.0).with_step(0.01)
}

static PARAMS: [ParamSpec; 20] = [
    ParamSpec::choice("mode", "Mode", &MODE_LABELS, 0),
    // One control per voice whose unit depends on the mode: semitones or scale steps.
    voice("v1", "Voice 1", 4.0),
    voice("v2", "Voice 2", -12.0),
    ParamSpec::choice("key", "Key", &KEY_LABELS, 0),
    ParamSpec::choice("scale", "Scale", &SCALE_LABELS, 0),
    level("lvl1", "Voice 1 Level", 0.0),
    level("lvl2", "Voice 2 Level", -60.0),
    ParamSpec::float("mix", "Mix", 0.0, 1.0, 0.5).with_step(0.001),
    quality_param(1),
    ParamSpec::float("output", "Output", -24.0, 12.0, 0.0)
        .with_step(0.1)
        .with_unit("dB"),
    // Appended: up to four voices, each with a pan.
    ParamSpec::int("voices", "Voices", 1, MAX_VOICES as i32, 2),
    voice("v3", "Voice 3", 7.0),
    voice("v4", "Voice 4", 12.0),
    level("lvl3", "Voice 3 Level", 0.0),
    level("lvl4", "Voice 4 Level", 0.0),
    pan("pan1", "Voice 1 Pan"),
    pan("pan2", "Voice 2 Pan"),
    pan("pan3", "Voice 3 Pan"),
    pan("pan4", "Voice 4 Pan"),
    ParamSpec::bool("drymute", "Mute Dry", false),
];

pub static DEF: DeviceDef = DeviceDef {
    id: "harmoniser",
    name: "Harmoniser",
    category: "Pitch",
    features: &["audio-effect", "pitch-shifter", "stereo"],
    params: &PARAMS,
    presets: Some(include_str!(
        "../../../../resources/presets/harmoniser.json"
    )),
    create: || Box::new(Harmoniser::default()),
    editor: Some(&editor::EDITOR),
    meter_slots: INTERVAL_SLOT + MAX_VOICES,
    ..DeviceDef::DEFAULTS
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Scale {
    Major,
    Minor,
}

const MAJOR: [i32; 7] = [0, 2, 4, 5, 7, 9, 11];
/// Natural minor.
const MINOR: [i32; 7] = [0, 2, 3, 5, 7, 8, 10];

/// The semitones that move `midi_note` by `degrees` steps of `scale` in `key` (0 = C): 2 is a
/// third, 4 a fifth, 7 an octave, negative down. A note outside the scale snaps to the nearest tone
/// in it first, so a passing note still gets a harmony.
pub fn diatonic_interval(midi_note: i32, key: i32, scale: Scale, degrees: i32) -> i32 {
    let steps = match scale {
        Scale::Major => &MAJOR,
        Scale::Minor => &MINOR,
    };
    let pc = (midi_note - key).rem_euclid(12);
    let (mut degree, mut best) = (0usize, 99);
    for (d, s) in steps.iter().enumerate() {
        let distance = (s - pc).abs();
        if distance < best {
            best = distance;
            degree = d;
        }
    }
    // Eleven semitones is one below the octave, not eleven above the tonic.
    if 12 - pc < best {
        degree = 7;
    }
    let from = if degree == 7 { 12 } else { steps[degree] };
    let target = degree as i32 + degrees;
    let to = steps[target.rem_euclid(7) as usize] + 12 * target.div_euclid(7);
    to - from
}

pub fn is_diatonic(p: &[f64]) -> bool {
    p[MODE] as f32 >= 0.5
}

/// How many voices sound, 1 to 4: `lround (jlimit (1, 4, value))`.
pub fn voice_count(p: &[f64]) -> usize {
    (p[VOICES] as f32).clamp(1.0, MAX_VOICES as f32).round() as usize
}

/// Voice `v`'s setting: semitones in fixed, scale steps in diatonic.
pub fn voice_steps(p: &[f64], v: usize) -> i32 {
    (p[STEPS[v]] as f32).clamp(-24.0, 24.0).round() as i32
}

pub fn voice_db(p: &[f64], v: usize) -> f32 {
    p[LEVELS[v]] as f32
}

/// -1 left to 1 right, as a balance: the centre is both channels at full level.
pub fn voice_pan(p: &[f64], v: usize) -> f32 {
    (p[PANS[v]] as f32).clamp(-1.0, 1.0)
}

pub fn key_index(p: &[f64]) -> i32 {
    (p[KEY] as f32).clamp(0.0, 11.0) as i32
}

pub fn scale_of(p: &[f64]) -> Scale {
    if p[SCALE] as f32 >= 0.5 {
        Scale::Minor
    } else {
        Scale::Major
    }
}

/// A note's MIDI number from its frequency: `lround (69 + 12 log2 (hz / 440))`.
pub fn midi_of(hz: f32) -> i32 {
    mul_add_f64(12.0, (f64::from(hz) / 440.0).log2(), 69.0).round() as i32
}

/// Voice `v`'s gain on channel `c` of `chans`: its level, and the side its pan leaves.
fn voice_gain(p: &[f64], v: usize, c: usize, chans: usize) -> f32 {
    let pan = voice_pan(p, v);
    let side = if chans < 2 {
        1.0
    } else if c == 0 {
        if pan > 0.0 { 1.0 - pan } else { 1.0 }
    } else if pan < 0.0 {
        1.0 + pan
    } else {
        1.0
    };
    // `decibelsToGain (db, -60)`: silent at its bottom.
    let db = voice_db(p, v);
    let g = if db > -60.0 { db_to_gain(db) } else { 0.0 };
    g * side
}

/// Nothing set on a voice yet: its interval is applied whatever it is.
const UNSET: i32 = 9999;

pub struct Harmoniser {
    voices: Voices,
    tracker: PitchTracker,
    /// How many voices the last block processed.
    sounding: usize,
    /// The last note the tracker was sure of.
    held: i32,
    /// The semitones each voice's shifter has.
    applied: [i32; MAX_VOICES],
}

impl Default for Harmoniser {
    fn default() -> Self {
        Self {
            voices: Voices::default(),
            tracker: PitchTracker::default(),
            sounding: 0,
            held: UNSET,
            applied: [UNSET; MAX_VOICES],
        }
    }
}

impl Processor for Harmoniser {
    fn activate(&mut self, sample_rate: f64, max_frames: u32) {
        let sr = if sample_rate > 0.0 {
            sample_rate
        } else {
            48_000.0
        };
        self.sounding = 0;
        self.tracker.prepare(sr);
        self.tracker.reset();
        self.held = UNSET;
        self.voices.activate(
            sr,
            max_frames,
            MAX_VOICES,
            quality_for(PARAMS[QUALITY].default),
        );
        self.applied = [UNSET; MAX_VOICES];
    }

    fn prime(&mut self, p: &[f64]) {
        self.voices.bank.select(quality_for(p[QUALITY]));
        self.applied = [UNSET; MAX_VOICES];
    }

    fn latency(&self) -> u32 {
        self.voices.latency()
    }

    fn process(&mut self, block: &mut Block, p: &[f64]) {
        let chans = block.channels().min(2);
        let n = block.frames();
        if chans == 0 || n == 0 || !self.voices.fits(n) {
            return;
        }
        // QUALITY moved: every interval forced onto the voices now in use.
        if self.voices.bank.select(quality_for(p[QUALITY])) {
            self.applied = [UNSET; MAX_VOICES];
        }

        self.voices.take_input(block, chans, n);
        self.tracker.process(&self.voices.mono[..n]);

        // A voice added since the last block starts clean.
        let count = voice_count(p);
        for v in self.sounding..count {
            self.voices.bank.voice(v).reset();
            self.applied[v] = UNSET;
        }
        self.sounding = count;

        // The note, not the intervals, is held while the tracker is unsure: holding intervals
        // dropped every voice to unison when QUALITY moved between notes.
        let hz = self.tracker.frequency();
        if self.tracker.clarity() > SURE_CLARITY && hz > 20.0 {
            self.held = midi_of(hz);
        }

        let diatonic = is_diatonic(p);
        for v in 0..count {
            let mut st = voice_steps(p, v);
            if diatonic {
                st = if self.held == UNSET {
                    0
                } else {
                    diatonic_interval(self.held, key_index(p), scale_of(p), st)
                };
            }
            if st != self.applied[v] {
                self.voices.bank.voice(v).set_semitones(st as f32);
                self.applied[v] = st;
            }
            block.set_meter(INTERVAL_SLOT + v, st as f32);
            self.voices.shift(v, n);
        }
        self.voices.delay_dry(chans, n);

        let m = (p[MIX] as f32).clamp(0.0, 1.0);
        let dry = dry_coeff(m, p[DRYMUTE]);
        let out = db_to_gain(p[OUTPUT] as f32);
        let v = &self.voices;
        for c in 0..chans {
            let mut g = [0.0f32; MAX_VOICES];
            for (k, gain) in g.iter_mut().enumerate().take(count) {
                *gain = voice_gain(p, k, c, chans);
            }
            let o = block.channel_mut(c);
            for i in 0..n {
                let mut w = 0.0f32;
                for k in 0..count {
                    w = fma(v.wet[k][i], g[k], w);
                }
                o[i] = fma(v.dry[c][i], dry, w * m) * out;
            }
        }
        block.set_meter(HZ_SLOT, hz);
        block.set_meter(CLARITY_SLOT, self.tracker.clarity());
    }
}
