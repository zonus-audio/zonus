//! A MIDI clip as the model handles it (the data half of `engine/MidiClip`): notes in ticks, the
//! events that are not notes, and a window onto them. Trimming hides notes rather than deleting
//! them, as trimming audio hides samples. Rendering it is the engine's (P2).

use crate::tempo_map::PPQN;

/// A note: its start and length together, so no edit can leave half of one.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Note {
    pub start_tick: i64,
    pub length_ticks: i64,
    pub note_number: i32,
    /// 1..=127
    pub velocity: i32,
    /// 1..=16
    pub channel: i32,
}

impl Note {
    pub fn end_tick(&self) -> i64 {
        self.start_tick + self.length_ticks
    }
}

/// Everything a clip holds that is not a note.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EventType {
    /// a: CC number, b: value
    Controller,
    /// b: 0..=16383, centre 8192
    PitchBend,
    /// a: program
    ProgramChange,
    /// b: pressure
    ChannelPressure,
    /// a: note, b: pressure
    PolyPressure,
}

impl EventType {
    /// The name a file holds: a name cannot be renumbered by accident.
    pub fn name(self) -> &'static str {
        match self {
            Self::Controller => "cc",
            Self::PitchBend => "bend",
            Self::ProgramChange => "prog",
            Self::ChannelPressure => "chpress",
            Self::PolyPressure => "polypress",
        }
    }

    /// `None` for a type from a later version, which is dropped quietly.
    pub fn from_name(n: &str) -> Option<Self> {
        Some(match n {
            "cc" => Self::Controller,
            "bend" => Self::PitchBend,
            "prog" => Self::ProgramChange,
            "chpress" => Self::ChannelPressure,
            "polypress" => Self::PolyPressure,
            _ => return None,
        })
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ClipEvent {
    pub tick: i64,
    pub kind: EventType,
    pub channel: i32,
    pub a: i32,
    pub b: i32,
}

/// C++ `FadeCurve::logarithmic`, the last fade shape a clip may name.
pub const LAST_FADE_CURVE: i32 = 4;

#[derive(Clone, Debug, PartialEq)]
pub struct MidiClip {
    pub name: String,
    /// Packed ARGB, 0 = inherit.
    pub colour: u32,
    pub timeline_start_tick: i64,
    /// The first visible tick within the note list.
    pub window_offset_tick: i64,
    pub window_length_ticks: i64,
    /// Velocity multiplier, 0..=4.
    pub gain: f32,
    pub muted: bool,
    pub reversed: bool,
    /// 0 = not looped.
    pub loop_length_ticks: i64,
    pub fade_in_ticks: i64,
    pub fade_out_ticks: i64,
    pub fade_in_curve: i32,
    pub fade_out_curve: i32,
    notes: Vec<Note>,
    events: Vec<ClipEvent>,
}

impl Default for MidiClip {
    fn default() -> Self {
        Self {
            name: String::new(),
            colour: 0,
            timeline_start_tick: 0,
            window_offset_tick: 0,
            window_length_ticks: 4 * i64::from(PPQN),
            gain: 1.0,
            muted: false,
            reversed: false,
            loop_length_ticks: 0,
            fade_in_ticks: 0,
            fade_out_ticks: 0,
            fade_in_curve: 1,
            fade_out_curve: 1,
            notes: Vec::new(),
            events: Vec::new(),
        }
    }
}

impl MidiClip {
    pub fn notes(&self) -> &[Note] {
        &self.notes
    }

    pub fn events(&self) -> &[ClipEvent] {
        &self.events
    }

    /// Kept sorted by start; one at an equal start goes after those already there.
    pub fn add_note(&mut self, n: Note) {
        let at = self.notes.partition_point(|x| x.start_tick <= n.start_tick);
        self.notes.insert(at, n);
    }

    /// Kept sorted by tick, the same way.
    pub fn add_event(&mut self, e: ClipEvent) {
        let at = self.events.partition_point(|x| x.tick <= e.tick);
        self.events.insert(at, e);
    }

    /// Both lists.
    pub fn clear(&mut self) {
        self.notes.clear();
        self.events.clear();
    }

    pub fn clear_notes(&mut self) {
        self.notes.clear();
    }

    pub fn window_end_tick(&self) -> i64 {
        self.window_offset_tick + self.window_length_ticks
    }

    /// A note sounds when it starts inside the window.
    pub fn note_sounds(n: &Note, window_offset: i64, window_end: i64) -> bool {
        n.start_tick >= window_offset && n.start_tick < window_end
    }

    /// Cut at a timeline tick into two clips; `None` when the tick is not inside the window. A note
    /// sounding across the cut is shortened on the left and continues as a fragment on the right;
    /// one a trim had hidden does not come back to life.
    pub fn split_at_timeline_tick(&self, timeline_tick: i64) -> Option<(MidiClip, MidiClip)> {
        let shift = self.timeline_start_tick - self.window_offset_tick;
        let cut = timeline_tick - shift;
        if cut <= self.window_offset_tick || cut >= self.window_end_tick() {
            return None;
        }
        let (mut left, mut right) = (self.clone(), self.clone());
        left.clear();
        right.clear();
        left.window_length_ticks = cut - self.window_offset_tick;
        right.window_offset_tick = cut;
        right.window_length_ticks = self.window_end_tick() - cut;
        right.timeline_start_tick = timeline_tick;
        for n in &self.notes {
            if n.start_tick >= cut {
                right.add_note(*n);
                continue;
            }
            left.add_note(if n.end_tick() > cut {
                Note {
                    length_ticks: cut - n.start_tick,
                    ..*n
                }
            } else {
                *n
            });
            if n.end_tick() > cut
                && Self::note_sounds(n, self.window_offset_tick, self.window_end_tick())
            {
                right.add_note(Note {
                    start_tick: cut,
                    length_ticks: n.end_tick() - cut,
                    ..*n
                });
            }
        }
        for e in &self.events {
            if e.tick < cut {
                left.add_event(*e)
            } else {
                right.add_event(*e)
            }
        }
        Some((left, right))
    }
}
