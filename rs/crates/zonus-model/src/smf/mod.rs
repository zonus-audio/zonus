//! Standard MIDI Files: reading into and writing from a [`Song`]. Pure functions of bytes.

mod events;
mod read;
mod report;
#[cfg(test)]
mod tests;
#[cfg(test)]
mod tests_robust;
mod write;

pub use read::read;
pub use write::{event_bytes, write};

use crate::midi_clip::{ClipEvent, Note};
use crate::timeline::TimeSignature;

pub const FILE_EXTENSIONS: [&str; 2] = ["mid", "midi"];

/// The largest number a variable-length quantity of four bytes holds.
const MAX_VLQ: u32 = 0x0FFF_FFFF;

/// Meta event types both directions use.
mod meta {
    pub const TRACK_NAME: u8 = 0x03;
    pub const MARKER: u8 = 0x06;
    pub const CUE_POINT: u8 = 0x07;
    pub const END_OF_TRACK: u8 = 0x2F;
    pub const TEMPO: u8 = 0x51;
    pub const TIME_SIGNATURE: u8 = 0x58;
}

/// Whether the path has a MIDI file's extension, in any case.
pub fn is_midi_file(path: &std::path::Path) -> bool {
    path.extension()
        .is_some_and(|ext| FILE_EXTENSIONS.iter().any(|e| ext.eq_ignore_ascii_case(e)))
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Track {
    pub name: String,
    pub notes: Vec<Note>,
    pub events: Vec<ClipEvent>,
    /// The last note's end or the last event's tick, whichever is later.
    pub end_tick: i64,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TempoChange {
    pub tick: i64,
    pub bpm: f64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MeterChange {
    pub tick: i64,
    pub sig: TimeSignature,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Marker {
    pub tick: i64,
    pub name: String,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Song {
    pub name: String,
    /// The file's format: 0, 1 or 2.
    pub file_type: i32,
    pub tracks: Vec<Track>,
    pub tempo: Vec<TempoChange>,
    pub meter: Vec<MeterChange>,
    pub markers: Vec<Marker>,
    /// What the file held and the song does not, one line per kind.
    pub report: Vec<String>,
}

impl Default for Song {
    fn default() -> Self {
        Self {
            name: String::new(),
            file_type: 1,
            tracks: Vec::new(),
            tempo: Vec::new(),
            meter: Vec::new(),
            markers: Vec::new(),
            report: Vec::new(),
        }
    }
}

impl Song {
    /// Whether the song has any tempo, meter or marker.
    pub fn has_timing(&self) -> bool {
        !(self.tempo.is_empty() && self.meter.is_empty() && self.markers.is_empty())
    }
}
