//! The Metronome (C++ `MetronomeDevice`): the click as an instrument on a track. Inserted, it is
//! routed, levelled, soloed, muted, automated and bounced like anything else; the app's own
//! metronome stays as it is.
//!
//! **Two sources.** *Tempo* clicks on its own from the host's transport, only while it plays (a
//! metronome that clicks at a stopped transport is a fault), on the **felt** beat: 6/8 is two
//! clicks, not six. *MIDI* plays a click for every note it is sent, the note picking the sound
//! (the downbeat's, the accent's, the beat's for any other) and the velocity scaling it.
//!
//! The sound is `zonus_dsp::ClickVoice`, the app metronome's own, monophonic. It ignores its audio
//! input and adds to it rather than writing over it, so an instrument earlier in the chain keeps
//! its output.
//!
//! Class A: its arithmetic is the C++'s.

use zonus_device_sdk::{Block, DeviceDef, EditorContext, ParamSpec, Processor};
use zonus_dsp::ClickVoice;
use zonus_dsp::contract::mul_add_f64;

pub mod editor;

pub const SOURCE: usize = 0;
pub const DOWN_HZ: usize = 1;
pub const BEAT_HZ: usize = 2;
pub const DOWN_LEVEL: usize = 3;
pub const BEAT_LEVEL: usize = 4;
pub const LENGTH_MS: usize = 5;
pub const SUBDIV: usize = 6;
pub const STRIDE: usize = 7;
pub const DOWN_NOTE: usize = 8;
pub const SUB_LEVEL: usize = 9;
pub const SUB_HZ: usize = 10;
pub const ACCENT_LEVEL: usize = 11;
pub const ACCENT_HZ: usize = 12;
pub const ACCENT_NOTE: usize = 13;

static PARAMS: [ParamSpec; 14] = [
    ParamSpec::choice("source", "Source", &["Tempo", "MIDI"], 0),
    // The app metronome's own defaults, so inserting this and switching the app's click off is a
    // change of route and not of sound.
    ParamSpec::float("downHz", "Downbeat Pitch", 200.0, 4000.0, 1600.0)
        .with_step(1.0)
        .with_skew(0.4),
    ParamSpec::float("beatHz", "Beat Pitch", 200.0, 4000.0, 1000.0)
        .with_step(1.0)
        .with_skew(0.4),
    ParamSpec::float("downLevel", "Downbeat Level", 0.0, 1.0, 0.5).with_step(0.001),
    ParamSpec::float("beatLevel", "Beat Level", 0.0, 1.0, 0.32).with_step(0.001),
    ParamSpec::float("lengthMs", "Click Length", 5.0, 200.0, 40.0).with_step(1.0),
    // Tempo only: clicks per felt beat.
    ParamSpec::choice("subdiv", "Subdivision", &["1", "2", "3", "4"], 0),
    // Tempo only: every Nth felt beat of the bar.
    ParamSpec::choice(
        "stride",
        "Every",
        &["Beat", "2nd (half time)", "4th (a bar in 4/4)"],
        0,
    ),
    // MIDI only: which note is the downbeat. 76 is GM High Wood Block, what the app's Fill with
    // Click writes.
    ParamSpec::float("downNote", "Downbeat Note", 0.0, 127.0, 76.0).with_step(1.0),
    // The beat's level times 0.45.
    ParamSpec::float("subLevel", "Subdivision Level", 0.0, 1.0, 0.144).with_step(0.001),
    ParamSpec::float("subHz", "Subdivision Pitch", 200.0, 4000.0, 1000.0)
        .with_step(1.0)
        .with_skew(0.4),
    ParamSpec::float("accentLevel", "Accent Level", 0.0, 1.0, 0.42).with_step(0.001),
    ParamSpec::float("accentHz", "Accent Pitch", 200.0, 4000.0, 1300.0)
        .with_step(1.0)
        .with_skew(0.4),
    // 75 is GM Claves, what Fill with Click writes for an accent.
    ParamSpec::float("accentNote", "Accent Note", 0.0, 127.0, 75.0).with_step(1.0),
];

pub static DEF: DeviceDef = DeviceDef {
    id: "metronome",
    name: "Metronome",
    category: "Instrument",
    features: &["instrument", "stereo"],
    midi_in: true,
    params: &PARAMS,
    create: || Box::new(Metronome::default()),
    editor: Some(&editor::EDITOR),
    ..DeviceDef::DEFAULTS
};

/// Where the beats come from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Source {
    Tempo,
    Midi,
}

impl Source {
    pub fn of(p: &[f64]) -> Source {
        if p[SOURCE] as f32 as i32 == 0 {
            Source::Tempo
        } else {
            Source::Midi
        }
    }
}

/// Whether the editor's control applies under the source the device is on.
pub fn tempo_only(c: &EditorContext) -> bool {
    (c.value(SOURCE).round() as i32) == 0
}

pub fn midi_only(c: &EditorContext) -> bool {
    !tempo_only(c)
}

/// Which of the four sounds a click plays: the app metronome's accents.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Downbeat,
    Accent,
    Beat,
    Subdivision,
}

/// A compound meter is written in eighths and felt in dotted beats: 6/8, 9/8, 12/8. Three eighths
/// are one felt beat there, where 3/8 itself is a bar of three, felt as three.
fn is_compound(numerator: i32, denominator: i32) -> bool {
    denominator == 8 && numerator > 3 && numerator % 3 == 0
}

/// How many quarter notes one felt beat is: 1.5 in a compound meter, `4 / denominator` otherwise.
pub fn quarters_per_beat(numerator: i32, denominator: i32) -> f64 {
    if denominator <= 0 {
        1.0
    } else if is_compound(numerator, denominator) {
        1.5
    } else {
        4.0 / f64::from(denominator)
    }
}

/// How many felt beats a bar has: what decides where the downbeat falls.
pub fn beats_per_bar(numerator: i32, denominator: i32) -> i32 {
    if numerator <= 0 {
        4
    } else if is_compound(numerator, denominator) {
        numerator / 3
    } else {
        numerator
    }
}

/// A click to start `offset` frames into the piece.
#[derive(Clone, Copy, Debug, Default)]
struct Hit {
    offset: usize,
    amp: f32,
    hz: f64,
}

/// The most clicks one piece holds (C++ `Pulses`): more subdivided beats than a block holds at any
/// usable tempo.
const MAX_HITS: usize = 64;

/// The clicks of one piece, in a fixed array: this runs on the audio thread.
struct Pulses {
    items: [Hit; MAX_HITS],
    count: usize,
}

impl Pulses {
    fn add(&mut self, p: &[f64], offset: usize, kind: Kind, velocity_scale: f32) {
        if self.count >= MAX_HITS {
            return;
        }
        self.items[self.count] = Hit {
            offset,
            amp: level_for(p, kind) * velocity_scale,
            hz: hz_for(p, kind),
        };
        self.count += 1;
    }
}

/// The pitch a kind of click plays at.
fn hz_for(p: &[f64], k: Kind) -> f64 {
    let i = match k {
        Kind::Downbeat => DOWN_HZ,
        Kind::Accent => ACCENT_HZ,
        Kind::Beat => BEAT_HZ,
        Kind::Subdivision => SUB_HZ,
    };
    f64::from(p[i] as f32)
}

/// The level a kind of click plays at.
fn level_for(p: &[f64], k: Kind) -> f32 {
    let i = match k {
        Kind::Downbeat => DOWN_LEVEL,
        Kind::Accent => ACCENT_LEVEL,
        Kind::Beat => BEAT_LEVEL,
        Kind::Subdivision => SUB_LEVEL,
    };
    p[i] as f32
}

/// Every click a running transport puts inside a piece of `frames` at `rate` (C++
/// `pulsesFromPlayHead`). The transport's tempo at the piece's start holds across it, as a plug-in
/// is told it.
fn pulses_from_transport(block: &Block, p: &[f64], rate: f64, frames: usize, out: &mut Pulses) {
    let t = block.transport();
    if !t.playing {
        return;
    }
    let (Some(bpm), Some(ppq)) = ((t.tempo > 0.0).then_some(t.tempo), block.position_beats())
    else {
        return;
    };
    let (num, den) = match t.signature {
        Some((n, d)) => (if n > 0 { n } else { 4 }, if d > 0 { d } else { 4 }),
        None => (4, 4),
    };
    let qpb = quarters_per_beat(num, den);
    let per_bar = beats_per_bar(num, den);
    let div = 1 + p[SUBDIV] as f32 as i32;
    let stride = match p[STRIDE] as f32 as i32 {
        2 => 4,
        1 => 2,
        _ => 1,
    };
    let step = qpb / f64::from(div);

    let per_sample = bpm / (60.0 * rate);
    let p0 = ppq;
    // Fused, as clang compiles the C++ (the one `fmadd` in `pulsesFromPlayHead`).
    let p1 = mul_add_f64(per_sample, frames as f64, p0);
    if per_sample <= 0.0 || step <= 0.0 {
        return;
    }
    const EPS: f64 = 1.0e-9;
    let mut k = (p0 / step - EPS).ceil() as i64;
    while (k as f64) * step < p1 - EPS {
        let at = k as f64 * step;
        let offset = ((at - p0) / per_sample) as i32;
        if offset >= 0 && (offset as usize) < frames {
            let div = i64::from(div);
            let on_beat = k.rem_euclid(div) == 0;
            let beat_index = k.div_euclid(div);
            let in_bar = if per_bar > 0 {
                beat_index.rem_euclid(i64::from(per_bar))
            } else {
                0
            };
            // The stride counts beats within the bar, so half time marks the same beats however
            // the transport got here; a dropped beat takes its subdivisions with it.
            if stride == 1 || in_bar % stride == 0 {
                let kind = if !on_beat {
                    Kind::Subdivision
                } else if in_bar == 0 {
                    Kind::Downbeat
                } else {
                    Kind::Beat
                };
                out.add(p, offset as usize, kind, 1.0);
            }
        }
        k += 1;
    }
}

pub struct Metronome {
    rate: f64,
    voice: ClickVoice,
    pulses: Pulses,
}

impl Default for Metronome {
    fn default() -> Self {
        Self {
            rate: 44100.0,
            voice: ClickVoice::default(),
            pulses: Pulses {
                items: [Hit::default(); MAX_HITS],
                count: 0,
            },
        }
    }
}

impl Processor for Metronome {
    fn activate(&mut self, sample_rate: f64, _max_frames: u32) {
        self.rate = if sample_rate > 0.0 {
            sample_rate
        } else {
            44100.0
        };
        self.voice.prepare(self.rate);
    }

    fn process(&mut self, block: &mut Block, p: &[f64]) {
        let frames = block.frames();
        let channels = block.channels();
        if frames == 0 || channels == 0 {
            return;
        }
        self.pulses.count = 0;
        match Source::of(p) {
            Source::Tempo => pulses_from_transport(block, p, self.rate, frames, &mut self.pulses),
            Source::Midi => {
                let down = p[DOWN_NOTE] as f32 as i32;
                let accent = p[ACCENT_NOTE] as f32 as i32;
                for m in block.midi() {
                    if !m.is_note_on() {
                        continue;
                    }
                    let offset = (m.offset as usize).min(frames - 1);
                    let n = i32::from(m.data[1]);
                    let kind = if n == down {
                        Kind::Downbeat
                    } else if n == accent {
                        Kind::Accent
                    } else {
                        Kind::Beat
                    };
                    self.pulses
                        .add(p, offset, kind, f32::from(m.data[2]) / 127.0);
                }
            }
        }
        // Added, not written over: an instrument earlier in the chain keeps its output.
        let length = f64::from(p[LENGTH_MS] as f32);
        let mut next = 0;
        for i in 0..frames {
            while next < self.pulses.count && self.pulses.items[next].offset == i {
                let h = self.pulses.items[next];
                next += 1;
                self.voice.start(h.hz, h.amp, length);
            }
            let s = self.voice.next_sample();
            if s != 0.0 {
                for c in 0..channels {
                    block.channel_mut(c)[i] += s;
                }
            }
        }
    }
}
