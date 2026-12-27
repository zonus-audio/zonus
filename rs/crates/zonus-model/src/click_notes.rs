//! Where a click's beats are, and what each one sounds like as MIDI (the C++
//! `engine/ClickNotes.h`).
//!
//! Shared by Fill with Click and the REAPER importer, so an imported click and a regenerated one
//! land on the same beats. In beats, not ticks or samples: each caller converts once.

use crate::meter_map::{MeterMap, Pulse};
use crate::timeline::TimeSignature;

/// How strong a click is, strongest first. Four levels sound; `Off` is a beat a pattern silences.
/// The values are never persisted (settings name the accents).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Accent {
    Downbeat = 0,
    Accent = 1,
    #[default]
    Beat = 2,
    Subdivision = 3,
    Off = 4,
}

pub const NUM_SOUNDING_ACCENTS: usize = 4;
pub const SOUNDING_ACCENTS: [Accent; NUM_SOUNDING_ACCENTS] = [
    Accent::Downbeat,
    Accent::Accent,
    Accent::Beat,
    Accent::Subdivision,
];

/// Where a sounding accent's values live in an array; `Off` answers the beat's slot.
pub fn slot_of(a: Accent) -> usize {
    if a == Accent::Off {
        Accent::Beat as usize
    } else {
        a as usize
    }
}

/// The name an accent is stored under.
pub fn name_of(a: Accent) -> &'static str {
    match a {
        Accent::Downbeat => "downbeat",
        Accent::Accent => "accent",
        Accent::Beat => "beat",
        Accent::Subdivision => "subdivision",
        Accent::Off => "off",
    }
}

/// The default distance a subdivision sits under the beat, in level and velocity.
pub const SUBDIVISION_LEVEL: f32 = 0.45;

/// A velocity at `SUBDIVISION_LEVEL` of a beat's, never zero (a note-on at zero is a note-off).
pub fn subdivision_velocity_for(beat_velocity: i32) -> i32 {
    ((beat_velocity as f32 * SUBDIVISION_LEVEL + 0.5) as i32).max(1)
}

/// What one accent sounds like as a tone.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Sound {
    /// Linear gain.
    pub level: f32,
    pub hz: f64,
    pub length_ms: i32,
}

impl Default for Sound {
    fn default() -> Self {
        Self {
            level: 0.32,
            hz: 1000.0,
            length_ms: 40,
        }
    }
}

/// The tone each accent starts with: what the click always sounded like.
pub fn default_sound(a: Accent) -> Sound {
    let s = |level, hz| Sound {
        level,
        hz,
        length_ms: 40,
    };
    match a {
        Accent::Downbeat => s(0.5, 1600.0),
        Accent::Accent => s(0.42, 1300.0),
        Accent::Beat => s(0.32, 1000.0),
        Accent::Subdivision => s(0.32 * SUBDIVISION_LEVEL, 1000.0),
        Accent::Off => s(0.0, 1000.0),
    }
}

// --- accent patterns ------------------------------------------------------------------------

/// Which accent each FELT beat of a bar gets. Shorter than the bar is padded with plain beats,
/// longer is cut; at most `CAPACITY` beats.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Pattern {
    beats: Vec<Accent>,
}

impl Pattern {
    pub const CAPACITY: usize = 32;

    fn clamp_len(beats_per_bar: i32) -> usize {
        beats_per_bar.clamp(1, Self::CAPACITY as i32) as usize
    }

    pub fn len(&self) -> usize {
        self.beats.len()
    }

    pub fn is_empty(&self) -> bool {
        self.beats.is_empty()
    }

    /// The accent of felt beat `beat_in_bar` (0 the first).
    pub fn at(&self, beat_in_bar: i32) -> Accent {
        let i = beat_in_bar.max(0) as usize;
        match self.beats.get(i) {
            Some(a) => *a,
            None if i == 0 => Accent::Downbeat,
            None => Accent::Beat,
        }
    }

    /// A bar with no pattern: a downbeat, then plain beats.
    pub fn default_for(beats_per_bar: i32) -> Self {
        Self {
            beats: (0..Self::clamp_len(beats_per_bar))
                .map(|i| {
                    if i == 0 {
                        Accent::Downbeat
                    } else {
                        Accent::Beat
                    }
                })
                .collect(),
        }
    }

    /// This pattern at exactly `beats_per_bar` beats.
    pub fn fitted_to(&self, beats_per_bar: i32) -> Self {
        Self {
            beats: (0..Self::clamp_len(beats_per_bar))
                .map(|i| self.at(i as i32))
                .collect(),
        }
    }

    /// One character per felt beat: `D` downbeat, `A` accent, `.` or `-` off, anything else a
    /// plain beat.
    pub fn parse(text: &str) -> Self {
        Self {
            beats: text
                .bytes()
                .take(Self::CAPACITY)
                .map(|c| match c {
                    b'D' | b'd' => Accent::Downbeat,
                    b'A' | b'a' => Accent::Accent,
                    b'.' | b'-' => Accent::Off,
                    _ => Accent::Beat,
                })
                .collect(),
        }
    }

    pub fn to_text(&self) -> String {
        self.beats
            .iter()
            .map(|a| match a {
                Accent::Downbeat => 'D',
                Accent::Accent => 'A',
                Accent::Off => '.',
                _ => 'B',
            })
            .collect()
    }

    /// Felt beat `beat` moved to its next accent, at `beats_per_bar` beats.
    pub fn with_cycled(&self, beat: i32, beats_per_bar: i32) -> Self {
        let mut p = self.fitted_to(beats_per_bar);
        if let Some(a) = usize::try_from(beat).ok().and_then(|b| p.beats.get_mut(b)) {
            *a = Self::cycled(*a);
        }
        p
    }

    /// Downbeat, accent, beat, off, and round again.
    pub fn cycled(a: Accent) -> Accent {
        match a {
            Accent::Downbeat => Accent::Accent,
            Accent::Accent => Accent::Beat,
            Accent::Beat => Accent::Off,
            Accent::Off | Accent::Subdivision => Accent::Downbeat,
        }
    }
}

/// The patterns, one per time signature; one equal to its signature's default is not stored.
#[derive(Clone, Debug, Default)]
pub struct PatternTable {
    entries: Vec<(TimeSignature, Pattern)>,
}

impl PatternTable {
    pub const CAPACITY: usize = 32;

    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    /// The stored patterns, in the order they were first set.
    pub fn entries(&self) -> &[(TimeSignature, Pattern)] {
        &self.entries
    }

    pub fn find(&self, sig: TimeSignature) -> Option<&Pattern> {
        self.entries.iter().find(|(s, _)| *s == sig).map(|(_, p)| p)
    }

    /// The pattern `sig` plays: its own, or the default.
    pub fn pattern_for(&self, sig: TimeSignature) -> Pattern {
        match self.find(sig) {
            Some(p) => p.fitted_to(sig.beats_per_bar()),
            None => Pattern::default_for(sig.beats_per_bar()),
        }
    }

    /// Sets `sig`'s pattern, fitted to its bar; the default removes the entry. False only when
    /// the table is full and `sig` is new.
    pub fn set(&mut self, sig: TimeSignature, pattern: &Pattern) -> bool {
        let fitted = pattern.fitted_to(sig.beats_per_bar());
        if fitted == Pattern::default_for(sig.beats_per_bar()) {
            self.remove(sig);
            return true;
        }
        if let Some((_, p)) = self.entries.iter_mut().find(|(s, _)| *s == sig) {
            *p = fitted;
            return true;
        }
        if self.entries.len() >= Self::CAPACITY {
            return false;
        }
        self.entries.push((sig, fitted));
        true
    }

    /// A click on a pattern cell.
    pub fn cycle(&mut self, sig: TimeSignature, beat_in_bar: i32) -> bool {
        if beat_in_bar < 0 || beat_in_bar >= sig.beats_per_bar() {
            return false;
        }
        let p = self
            .pattern_for(sig)
            .with_cycled(beat_in_bar, sig.beats_per_bar());
        self.set(sig, &p)
    }

    pub fn remove(&mut self, sig: TimeSignature) {
        self.entries.retain(|(s, _)| *s != sig);
    }
}

impl PartialEq for PatternTable {
    /// The same patterns for the same signatures, in any order.
    fn eq(&self, o: &Self) -> bool {
        self.entries.len() == o.entries.len()
            && self.entries.iter().all(|(s, p)| o.find(*s) == Some(p))
    }
}

/// The accent a felt beat plays: the pattern's, else the meter map's downbeat then plain beats.
pub fn beat_accent(
    patterns: Option<&PatternTable>,
    sig: TimeSignature,
    beat_in_bar: i32,
    meter_says_downbeat: bool,
) -> Accent {
    if let Some(p) = patterns.and_then(|t| t.find(sig)) {
        return p.at(beat_in_bar);
    }
    if meter_says_downbeat {
        Accent::Downbeat
    } else {
        Accent::Beat
    }
}

/// One click, relative to the span it was asked for.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Beat {
    /// Quarter-note beats from the start of the span.
    pub beat: f64,
    pub accent: Accent,
}

/// How often the click sounds: clicks per felt beat, and every Nth felt beat. Each 1..=8.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Rate {
    pub subdivision: i32,
    pub stride: i32,
}

impl Default for Rate {
    fn default() -> Self {
        Self {
            subdivision: 1,
            stride: 1,
        }
    }
}

impl Rate {
    pub fn clamped_subdivision(self) -> i32 {
        self.subdivision.clamp(1, 8)
    }

    pub fn clamped_stride(self) -> i32 {
        self.stride.clamp(1, 8)
    }
}

/// A generated click as MIDI: a note and a velocity per sounding accent. The defaults are the
/// metronome's own (GM wood blocks on channel 10, the accent on claves).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Voice {
    pub notes: [i32; NUM_SOUNDING_ACCENTS],
    pub velocities: [i32; NUM_SOUNDING_ACCENTS],
    pub channel: i32,
    pub length_beats: f64,
}

impl Default for Voice {
    fn default() -> Self {
        Self {
            notes: [76, 75, 77, 77],
            velocities: [110, 95, 80, subdivision_velocity_for(80)],
            channel: 10,
            length_beats: 0.125,
        }
    }
}

pub fn note_for(v: &Voice, a: Accent) -> i32 {
    v.notes[slot_of(a)]
}

/// Never 0 (a note-on at zero is a note-off), never above 127.
pub fn velocity_for(v: &Voice, a: Accent) -> i32 {
    v.velocities[slot_of(a)].clamp(1, 127)
}

/// Every felt beat of `[start_beat, end_beat)`, accented on the bar, with the rate applied: a
/// stride counted within the bar, subdivisions spaced by the gap to the next felt beat (the last
/// one's to the span's end). `max_beats` keeps a corrupt meter map from spinning the loop.
pub fn beats_in_span(
    meter: &MeterMap,
    start_beat: f64,
    end_beat: f64,
    rate: Rate,
    patterns: Option<&PatternTable>,
    max_beats: usize,
) -> Vec<Beat> {
    let mut out = Vec::new();
    if end_beat <= start_beat {
        return out;
    }
    let div = rate.clamped_subdivision();
    let stride = rate.clamped_stride();

    let mut pulses: Vec<Pulse> = Vec::new();
    let mut beat = start_beat;
    while pulses.len() < max_beats {
        let pulse = meter.pulse_at_or_after(beat);
        if pulse.beat >= end_beat {
            break;
        }
        beat = pulse.beat + 1.0e-6; // strictly forward
        pulses.push(pulse);
    }

    for (i, pulse) in pulses.iter().enumerate() {
        let in_bar = meter.position_at(pulse.beat).beat;
        if in_bar % stride != 0 {
            continue;
        }
        let accent = beat_accent(patterns, meter.meter_at(pulse.beat), in_bar, pulse.downbeat);
        if accent == Accent::Off {
            continue;
        }
        let here = pulse.beat;
        let next = pulses.get(i + 1).map_or(end_beat, |p| p.beat);
        let gap = (next - here) / f64::from(div);
        out.push(Beat {
            beat: here - start_beat,
            accent,
        });
        for j in 1..div {
            let at = here + gap * f64::from(j);
            if at >= end_beat {
                break;
            }
            out.push(Beat {
                beat: at - start_beat,
                accent: Accent::Subdivision,
            });
        }
    }
    out
}

/// `beats_in_span` with C++'s default cap.
pub const MAX_BEATS: usize = 100_000;
