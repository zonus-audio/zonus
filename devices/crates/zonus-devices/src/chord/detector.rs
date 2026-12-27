//! Polyphonic chord recognition for guitar (C++ `dsp::ChordDetector`, whose header carries the
//! reasoning): a bank of 49 normalised bandpasses, one a semitone from E2 to E6, each a note; the
//! loudest semitones picked one by one, each pick's fundamental, leakage and harmonics (from the
//! filter's own transfer function, partials at 2/h) subtracted before the next is judged; the
//! survivors folded into a chroma from their original levels; the chroma matched against a guitar's
//! vocabulary, the root in the bass breaking exact ties; a name only above a confidence and when the
//! notes explain the sound, and only once it has held for `steady` ms. Silence releases at once.
//!
//! Real-time safe once `prepare` has run.

use zonus_dsp::contract::mul_add as fma;

use crate::bandpass::{BandpassSvf, bandpass_response};

pub const LOW_MIDI: i32 = 40;
pub const HIGH_MIDI: i32 = 88;
pub const NUM_NOTES: usize = (HIGH_MIDI - LOW_MIDI + 1) as usize;
pub const MAX_VOICES: usize = 6;
pub const MAX_HARMONIC: usize = 6;
pub const BANK_Q: f64 = 30.0;
pub const HARMONIC_ROLLOFF: f32 = 2.0;

const RELATIVE_FLOOR: f32 = 0.10;
const PRESENCE_THRESHOLD: f32 = 0.25;
const KNOWN_THRESHOLD: f32 = 0.55;
const BASS_BONUS: f32 = 1.02;
const SUBTRACTION_FLOOR: f32 = 0.02;
const EXPLAINED_FLOOR: f32 = 0.70;

/// What was heard. The order is the C++ enum's, which the device publishes as a number.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Quality {
    #[default]
    None,
    Single,
    Fifth,
    Major,
    Minor,
    Dim,
    Aug,
    Sus2,
    Sus4,
    Dom7,
    Maj7,
    Min7,
    Sixth,
    Add9,
}

impl Quality {
    pub const ALL: [Quality; 14] = [
        Quality::None,
        Quality::Single,
        Quality::Fifth,
        Quality::Major,
        Quality::Minor,
        Quality::Dim,
        Quality::Aug,
        Quality::Sus2,
        Quality::Sus4,
        Quality::Dom7,
        Quality::Maj7,
        Quality::Min7,
        Quality::Sixth,
        Quality::Add9,
    ];

    pub fn from_index(i: i32) -> Quality {
        Self::ALL
            .get(i.max(0) as usize)
            .copied()
            .unwrap_or_default()
    }

    pub fn index(self) -> i32 {
        Self::ALL.iter().position(|&q| q == self).unwrap_or(0) as i32
    }

    pub fn suffix(self) -> &'static str {
        match self {
            Quality::Fifth => "5",
            Quality::Minor => "m",
            Quality::Dim => "dim",
            Quality::Aug => "aug",
            Quality::Sus2 => "sus2",
            Quality::Sus4 => "sus4",
            Quality::Dom7 => "7",
            Quality::Maj7 => "maj7",
            Quality::Min7 => "m7",
            Quality::Sixth => "6",
            Quality::Add9 => "add9",
            Quality::None | Quality::Single | Quality::Major => "",
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct ChordResult {
    pub known: bool,
    pub root_pc: i32,
    pub quality: Quality,
    pub bass_pc: i32,
    pub confidence: f32,
    pub explained: f32,
    pub chroma: [f32; 12],
    pub num_voices: i32,
}

pub const PITCH_CLASSES: [&str; 12] = [
    "C", "C#", "D", "D#", "E", "F", "F#", "G", "G#", "A", "A#", "B",
];

pub fn pitch_class_name(pc: i32) -> &'static str {
    if (0..12).contains(&pc) {
        PITCH_CLASSES[pc as usize]
    } else {
        "-"
    }
}

/// The name to show, the root and the bass transposed down by `capo`; empty when nothing is known.
/// A bass that is not the root makes it a slash chord.
pub fn chord_name(r: &ChordResult, capo: i32) -> String {
    if !r.known {
        return String::new();
    }
    let shift = |pc: i32| ((pc - capo) % 12 + 12) % 12;
    let mut name = format!(
        "{}{}",
        pitch_class_name(shift(r.root_pc)),
        r.quality.suffix()
    );
    if r.quality != Quality::Single && r.bass_pc >= 0 && r.bass_pc != r.root_pc {
        name.push('/');
        name.push_str(pitch_class_name(shift(r.bass_pc)));
    }
    name
}

struct Shape {
    quality: Quality,
    count: usize,
    intervals: [i32; 4],
}

/// The guitar-shaped vocabulary, in the order an exact tie goes.
const SHAPES: [Shape; 12] = [
    Shape {
        quality: Quality::Fifth,
        count: 2,
        intervals: [0, 7, 0, 0],
    },
    Shape {
        quality: Quality::Major,
        count: 3,
        intervals: [0, 4, 7, 0],
    },
    Shape {
        quality: Quality::Minor,
        count: 3,
        intervals: [0, 3, 7, 0],
    },
    Shape {
        quality: Quality::Dom7,
        count: 4,
        intervals: [0, 4, 7, 10],
    },
    Shape {
        quality: Quality::Min7,
        count: 4,
        intervals: [0, 3, 7, 10],
    },
    Shape {
        quality: Quality::Maj7,
        count: 4,
        intervals: [0, 4, 7, 11],
    },
    Shape {
        quality: Quality::Sus2,
        count: 3,
        intervals: [0, 2, 7, 0],
    },
    Shape {
        quality: Quality::Sus4,
        count: 3,
        intervals: [0, 5, 7, 0],
    },
    Shape {
        quality: Quality::Add9,
        count: 4,
        intervals: [0, 2, 4, 7],
    },
    Shape {
        quality: Quality::Sixth,
        count: 4,
        intervals: [0, 4, 7, 9],
    },
    Shape {
        quality: Quality::Dim,
        count: 3,
        intervals: [0, 3, 6, 0],
    },
    Shape {
        quality: Quality::Aug,
        count: 3,
        intervals: [0, 4, 8, 0],
    },
];

fn midi_to_hz(midi: i32) -> f32 {
    440.0 * 2.0f32.powf((midi - 69) as f32 / 12.0)
}

#[derive(Clone, Copy, Debug)]
struct Subtraction {
    target: usize,
    gain: f32,
}

pub struct ChordDetector {
    sr: f64,
    bank: [BandpassSvf; NUM_NOTES],
    acc: [f64; NUM_NOTES],
    smoothed: [f32; NUM_NOTES],
    work: [f32; NUM_NOTES],
    centre_hz: [f32; NUM_NOTES],
    subs: Vec<Subtraction>,
    sub_start: [usize; NUM_NOTES],
    sub_count: [usize; NUM_NOTES],
    hop_fill: usize,
    hop_sum_sq: f64,
    hop_size: usize,
    smooth_coeff: f32,
    gate_gain: f32,
    steady_ms: f32,
    candidate_root: i32,
    candidate_quality: Quality,
    candidate_held_ms: f32,
    out: ChordResult,
    level: f32,
}

impl Default for ChordDetector {
    fn default() -> Self {
        Self {
            sr: 48_000.0,
            bank: [BandpassSvf::default(); NUM_NOTES],
            acc: [0.0; NUM_NOTES],
            smoothed: [0.0; NUM_NOTES],
            work: [0.0; NUM_NOTES],
            centre_hz: [0.0; NUM_NOTES],
            subs: Vec::new(),
            sub_start: [0; NUM_NOTES],
            sub_count: [0; NUM_NOTES],
            hop_fill: 0,
            hop_sum_sq: 0.0,
            hop_size: 1024,
            smooth_coeff: 0.0,
            gate_gain: 0.0056,
            steady_ms: 300.0,
            candidate_root: -1,
            candidate_quality: Quality::None,
            candidate_held_ms: 0.0,
            out: ChordResult {
                root_pc: -1,
                bass_pc: -1,
                ..ChordResult::default()
            },
            level: 0.0,
        }
    }
}

impl ChordDetector {
    /// Sets the rate and builds the bank and what each note subtracts. Not on the audio thread.
    pub fn prepare(&mut self, sample_rate: f64) {
        self.sr = sample_rate;
        self.hop_size = ((sample_rate * 0.021) as usize).max(256);
        for i in 0..NUM_NOTES {
            self.centre_hz[i] = midi_to_hz(LOW_MIDI + i as i32);
            self.bank[i].set(f64::from(self.centre_hz[i]), BANK_Q, self.sr);
        }
        self.subs.clear();
        self.subs.reserve(NUM_NOTES * 12);
        for j in 0..NUM_NOTES {
            self.sub_start[j] = self.subs.len();
            for h in 1..=MAX_HARMONIC {
                let fh = f64::from(self.centre_hz[j]) * h as f64;
                if fh > self.sr * 0.45 {
                    break;
                }
                let amp = if h == 1 {
                    1.0
                } else {
                    HARMONIC_ROLLOFF / h as f32
                };
                for t in 0..NUM_NOTES {
                    let away = 12.0 * (fh as f32 / self.centre_hz[t]).log2();
                    if away.abs() > 1.2 {
                        continue;
                    }
                    let (re, im) =
                        bandpass_response(f64::from(self.centre_hz[t]), BANK_Q, fh, self.sr);
                    let g = amp * re.hypot(im) as f32;
                    if g > SUBTRACTION_FLOOR {
                        self.subs.push(Subtraction { target: t, gain: g });
                    }
                }
            }
            self.sub_count[j] = self.subs.len() - self.sub_start[j];
        }
        let hop_ms = 1000.0 * self.hop_size as f32 / self.sr as f32;
        self.smooth_coeff = (-hop_ms / 60.0).exp();
        self.reset();
    }

    pub fn reset(&mut self) {
        for f in &mut self.bank {
            f.reset();
        }
        self.acc = [0.0; NUM_NOTES];
        self.smoothed = [0.0; NUM_NOTES];
        self.work = [0.0; NUM_NOTES];
        self.hop_fill = 0;
        self.hop_sum_sq = 0.0;
        self.candidate_root = -1;
        self.candidate_quality = Quality::None;
        self.candidate_held_ms = 0.0;
        self.out = ChordResult {
            root_pc: -1,
            bass_pc: -1,
            ..ChordResult::default()
        };
        self.level = 0.0;
    }

    /// The gate, dB: below it nothing is analysed.
    pub fn set_gate_db(&mut self, db: f32) {
        self.gate_gain = if db > -100.0 {
            10.0f32.powf(db * 0.05)
        } else {
            0.0
        };
    }

    /// How long a new chord must hold before it replaces the one shown.
    pub fn set_steady_ms(&mut self, ms: f32) {
        self.steady_ms = ms.max(20.0);
    }

    pub fn result(&self) -> ChordResult {
        let mut r = self.out;
        r.known = r.root_pc >= 0 && r.quality != Quality::None;
        r
    }

    /// The last hop's RMS.
    pub fn level(&self) -> f32 {
        self.level
    }

    pub fn process(&mut self, mono: &[f32]) {
        for &x in mono {
            self.hop_sum_sq += f64::from(x) * f64::from(x);
            for b in 0..NUM_NOTES {
                let y = self.bank[b].process(x);
                self.acc[b] += f64::from(y) * f64::from(y);
            }
            self.hop_fill += 1;
            if self.hop_fill >= self.hop_size {
                self.analyse();
            }
        }
    }

    fn analyse(&mut self) {
        let inv = 1.0 / self.hop_fill as f64;
        let rms = (self.hop_sum_sq * inv).sqrt() as f32;
        let c = self.smooth_coeff;
        for i in 0..NUM_NOTES {
            let band = (self.acc[i] * inv).sqrt() as f32;
            self.smoothed[i] = fma(c, self.smoothed[i], (1.0 - c) * band);
            self.acc[i] = 0.0;
        }
        let hop_ms = 1000.0 * self.hop_fill as f32 / self.sr as f32;
        self.hop_fill = 0;
        self.hop_sum_sq = 0.0;
        self.level = rms;

        if rms < self.gate_gain {
            self.candidate_root = -1;
            self.candidate_quality = Quality::None;
            self.candidate_held_ms = 0.0;
            self.out = ChordResult {
                root_pc: -1,
                bass_pc: -1,
                ..ChordResult::default()
            };
            return;
        }

        self.work = self.smoothed;
        let peak = self.work.iter().fold(0.0f32, |m, &v| m.max(v));
        let mut voices = [0usize; MAX_VOICES];
        let mut num_voices = 0;
        let mut lowest: Option<usize> = None;
        while num_voices < MAX_VOICES && peak > 0.0 {
            let mut best = None;
            let mut best_val = 0.0f32;
            for (i, &w) in self.work.iter().enumerate() {
                if w > best_val {
                    best_val = w;
                    best = Some(i);
                }
            }
            let Some(best) = best.filter(|_| best_val >= peak * RELATIVE_FLOOR) else {
                break;
            };
            voices[num_voices] = best;
            num_voices += 1;
            lowest = Some(lowest.map_or(best, |l| l.min(best)));
            let start = self.sub_start[best];
            for sub in &self.subs[start..start + self.sub_count[best]] {
                let w = &mut self.work[sub.target];
                *w = (*w - best_val * sub.gain).max(0.0);
            }
        }

        let total_in: f64 = self.smoothed.iter().map(|&v| f64::from(v)).sum();
        let total_left: f64 = self.work.iter().map(|&v| f64::from(v)).sum();
        let explained = if total_in > 0.0 {
            (1.0 - total_left / total_in).clamp(0.0, 1.0) as f32
        } else {
            0.0
        };

        let mut chroma = [0.0f32; 12];
        for &v in &voices[..num_voices] {
            chroma[(LOW_MIDI as usize + v) % 12] += self.smoothed[v];
        }
        let chroma_peak = chroma.iter().fold(0.0f32, |m, &c| m.max(c));
        let mut chroma_total: f32 = chroma.iter().sum();
        if chroma_peak > 0.0 {
            for c in &mut chroma {
                *c /= chroma_peak;
            }
            chroma_total /= chroma_peak;
        } else {
            chroma_total = 0.0;
        }
        let present: [bool; 12] = std::array::from_fn(|pc| chroma[pc] >= PRESENCE_THRESHOLD);
        let num_present = present.iter().filter(|&&p| p).count();
        let bass_pc = lowest.map_or(-1, |l| ((LOW_MIDI as usize + l) % 12) as i32);

        let mut best_root = -1;
        let mut best_quality = Quality::None;
        let mut best_score = 0.0f32;
        if num_present == 1 {
            best_root = present.iter().position(|&p| p).map_or(-1, |p| p as i32);
            best_quality = Quality::Single;
            best_score = 1.0;
        } else if num_present >= 2 && chroma_total > 0.0 {
            for root in 0..12 {
                for shape in &SHAPES {
                    let mut matched = 0.0f32;
                    let mut covered = 0;
                    for &interval in &shape.intervals[..shape.count] {
                        let pc = ((root + interval) % 12) as usize;
                        matched += chroma[pc];
                        covered += usize::from(present[pc]);
                    }
                    let mut score =
                        (matched / chroma_total) * (covered as f32 / shape.count as f32);
                    if root == bass_pc {
                        score *= BASS_BONUS;
                    }
                    if score > best_score {
                        best_score = score;
                        best_root = root;
                        best_quality = shape.quality;
                    }
                }
            }
        }

        let known = best_root >= 0 && best_score >= KNOWN_THRESHOLD && explained >= EXPLAINED_FLOOR;
        if known && best_root == self.candidate_root && best_quality == self.candidate_quality {
            self.candidate_held_ms += hop_ms;
        } else {
            self.candidate_root = if known { best_root } else { -1 };
            self.candidate_quality = if known { best_quality } else { Quality::None };
            self.candidate_held_ms = 0.0;
        }
        if self.candidate_root >= 0 && self.candidate_held_ms >= self.steady_ms {
            self.out.root_pc = self.candidate_root;
            self.out.quality = self.candidate_quality;
            self.out.confidence = best_score.min(1.0);
        } else if self.candidate_root < 0 {
            self.out.root_pc = -1;
            self.out.quality = Quality::None;
            self.out.confidence = best_score.min(1.0);
        }
        self.out.explained = explained;
        self.out.bass_pc = bass_pc;
        self.out.num_voices = num_voices as i32;
        self.out.chroma = chroma;
    }
}

/// The pitch classes the named chord is built from: the root alone for a single note.
pub fn chord_tones(root: i32, quality: Quality) -> [bool; 12] {
    let mut tones = [false; 12];
    if !(0..12).contains(&root) {
        return tones;
    }
    if quality == Quality::Single {
        tones[root as usize] = true;
    } else if let Some(shape) = SHAPES.iter().find(|s| s.quality == quality) {
        for &i in &shape.intervals[..shape.count] {
            tones[((root + i) % 12) as usize] = true;
        }
    }
    tones
}
