//! Reading: the chunks, then each track's events.

use std::collections::HashMap;

use super::events::{Cursor, RawEvent, RawEvents};
use super::report::{Counts, LeftOut};
use super::{Marker, MeterChange, Song, TempoChange, Track, meta};
use crate::midi_clip::{ClipEvent, EventType, Note};
use crate::tempo_map::PPQN;
use crate::timeline::TimeSignature;

const NOT_MIDI: &str = "this is not a Standard MIDI File";
const SMPTE: &str = "this MIDI file is timed in SMPTE frames, which Zonus does not read";

/// The first controller number that is a channel-mode command.
const FIRST_MODE_CONTROLLER: u8 = 120;

/// Time stops here, so that no file, however long, overflows the conversion of its ticks.
const LAST_FILE_TICK: i64 = i64::MAX / 2 / PPQN as i64;

/// Reads a Standard MIDI File, bare or wrapped in RIFF.
pub fn read(bytes: &[u8]) -> Result<Song, String> {
    let file = if bytes.starts_with(b"RIFF") {
        riff_data(bytes).ok_or(NOT_MIDI)?
    } else {
        bytes
    };
    let mut cursor = Cursor::new(file);
    let (id, header) = chunk(&mut cursor).ok_or(NOT_MIDI)?;
    let mut header = Cursor::new(header);
    let (Some(file_type), Some(track_count), Some(division)) =
        (header.array(), header.array(), header.array())
    else {
        return Err(NOT_MIDI.into());
    };
    let file_type = u16::from_be_bytes(file_type);
    let division = u16::from_be_bytes(division);
    if id != *b"MThd" || file_type > 2 || division == 0 {
        return Err(NOT_MIDI.into());
    }
    if division & 0x8000 != 0 {
        return Err(SMPTE.into());
    }

    let mut reader = Reader {
        division: i64::from(division),
        song: Song {
            file_type: i32::from(file_type),
            ..Song::default()
        },
        left_out: Counts::default(),
        conductor_seen: false,
    };
    let declared = u16::from_be_bytes(track_count);
    let mut found = 0;
    while found < declared {
        // Some writers count their other chunks as tracks, so fewer may follow than declared.
        if found > 0 && cursor.is_empty() {
            break;
        }
        let (id, data) = chunk(&mut cursor).ok_or(NOT_MIDI)?;
        if id == *b"MTrk" {
            reader.track(data);
            found += 1;
        }
    }
    if !cursor.is_empty() {
        return Err(NOT_MIDI.into());
    }
    Ok(reader.finish())
}

fn chunk<'a>(cursor: &mut Cursor<'a>) -> Option<([u8; 4], &'a [u8])> {
    let id = cursor.array()?;
    let length = u32::from_be_bytes(cursor.array()?);
    Some((id, cursor.take(usize::try_from(length).ok()?)?))
}

/// The content of the `data` chunk of a RIFF file of the form RMID.
fn riff_data(bytes: &[u8]) -> Option<&[u8]> {
    let mut cursor = Cursor::new(bytes);
    cursor.take(8)?;
    if cursor.array()? != *b"RMID" {
        return None;
    }
    loop {
        let id: [u8; 4] = cursor.array()?;
        let length = usize::try_from(u32::from_le_bytes(cursor.array()?)).ok()?;
        let data = cursor.take(length)?;
        if id == *b"data" {
            return Some(data);
        }
        // RIFF pads its chunks to an even length.
        cursor.take(length % 2)?;
    }
}

fn text(data: &[u8]) -> String {
    match std::str::from_utf8(data) {
        Ok(text) => text.to_owned(),
        // Latin-1's bytes are the first 256 code points.
        Err(_) => data.iter().map(|b| char::from(*b)).collect(),
    }
}

struct Reader {
    division: i64,
    song: Song,
    left_out: Counts,
    conductor_seen: bool,
}

impl Reader {
    /// File ticks to the application's, to the nearest.
    fn tick(&self, file_tick: i64) -> i64 {
        (file_tick * i64::from(PPQN) + self.division / 2) / self.division
    }

    fn track(&mut self, data: &[u8]) {
        let mut name = None;
        let mut notes = NotePairing::default();
        let mut events = Vec::new();
        let mut sysex_open = false;
        let mut now = 0;
        for (delta, event) in RawEvents::new(data) {
            now = (now + i64::from(delta)).min(LAST_FILE_TICK);
            match event {
                RawEvent::Channel { status, a, b } => {
                    self.channel_message(now, [status, a, b], &mut notes, &mut events);
                }
                RawEvent::SysEx { starts, data } => {
                    // A message may be sent in several packets; it is still one message.
                    if starts || !sysex_open {
                        self.left_out.add(LeftOut::SysEx);
                    }
                    sysex_open = (starts || sysex_open) && data.last() != Some(&0xF7);
                }
                RawEvent::Meta { kind, data } => match kind {
                    meta::END_OF_TRACK => break,
                    meta::TRACK_NAME => {
                        name.get_or_insert_with(|| text(data));
                    }
                    _ => self.meta(self.tick(now), kind, data),
                },
            }
        }

        let name = name.unwrap_or_default();
        let notes = notes.finish(now, |tick| self.tick(tick));
        if notes.is_empty() && events.is_empty() {
            if !self.conductor_seen {
                self.conductor_seen = true;
                self.song.name = name;
            }
            return;
        }
        let ends = notes.iter().map(Note::end_tick);
        let end_tick = ends.chain(events.iter().map(|e| e.tick)).max();
        self.song.tracks.push(Track {
            name,
            notes,
            events,
            end_tick: end_tick.unwrap_or(0),
        });
    }

    fn channel_message(
        &mut self,
        now: i64,
        [status, a, b]: [u8; 3],
        notes: &mut NotePairing,
        events: &mut Vec<ClipEvent>,
    ) {
        let channel = status & 0x0F;
        let (kind, a, b) = match status & 0xF0 {
            0x90 if b > 0 => return notes.on(now, channel, a, b),
            0x80 | 0x90 => return notes.off(now, channel, a),
            0xB0 if a >= FIRST_MODE_CONTROLLER => return self.left_out.add(LeftOut::ChannelMode),
            0xA0 => (EventType::PolyPressure, a, i32::from(b)),
            0xB0 => (EventType::Controller, a, i32::from(b)),
            0xC0 => (EventType::ProgramChange, a, 0),
            0xD0 => (EventType::ChannelPressure, 0, i32::from(a)),
            _ => (EventType::PitchBend, 0, i32::from(b) << 7 | i32::from(a)),
        };
        events.push(ClipEvent {
            tick: self.tick(now),
            kind,
            channel: i32::from(channel) + 1,
            a: i32::from(a),
            b,
        });
    }

    fn meta(&mut self, tick: i64, kind: u8, data: &[u8]) {
        let left_out = match (kind, data) {
            (meta::MARKER | meta::CUE_POINT, _) => {
                let name = text(data);
                return self.song.markers.push(Marker { tick, name });
            }
            (meta::TEMPO, [a, b, c, ..]) => {
                let micros = u32::from_be_bytes([0, *a, *b, *c]);
                if micros > 0 {
                    let bpm = 60_000_000.0 / f64::from(micros);
                    self.song.tempo.push(TempoChange { tick, bpm });
                }
                return;
            }
            (meta::TIME_SIGNATURE, [numerator, power @ 0..=30, ..]) => {
                let sig = TimeSignature {
                    numerator: i32::from(*numerator),
                    denominator: 1 << power,
                }
                .normalised();
                return self.song.meter.push(MeterChange { tick, sig });
            }
            (0x05, _) => LeftOut::Lyric,
            // The specification reserves all of 01 to 0F for kinds of text.
            (0x01..=0x0F, _) => LeftOut::Text,
            (0x54, _) => LeftOut::SmpteOffset,
            (0x59, _) => LeftOut::KeySignature,
            (0x7F, _) => LeftOut::SequencerSpecific,
            _ => LeftOut::OtherMeta,
        };
        self.left_out.add(left_out);
    }

    fn finish(mut self) -> Song {
        self.song.tempo.sort_by_key(|t| t.tick);
        self.song.meter.sort_by_key(|m| m.tick);
        self.song.markers.sort_by_key(|m| m.tick);
        self.song.report = self.left_out.lines();
        if self.song.file_type == 2 {
            let line = "the file is type 2: its patterns were laid side by side as parts";
            self.song.report.push(line.into());
        }
        self.song
    }
}

/// A note in file ticks; pairing happens before rounding, which could merge distinct ticks.
struct FileNote {
    start: i64,
    /// `None` while it sounds.
    end: Option<i64>,
    channel: u8,
    key: u8,
    velocity: u8,
}

#[derive(Default)]
struct KeyState {
    /// The index of the note that sounds.
    sounding: Option<usize>,
    /// The tick where a new strike ended an older note. A note-off found later at that tick is the
    /// older note's: note-offs count first, whatever the file's order.
    struck_again_at: Option<i64>,
}

#[derive(Default)]
struct NotePairing {
    notes: Vec<FileNote>,
    keys: HashMap<(u8, u8), KeyState>,
}

impl NotePairing {
    fn on(&mut self, now: i64, channel: u8, key: u8, velocity: u8) {
        let state = self.keys.entry((channel, key)).or_default();
        if let Some(earlier) = state.sounding.replace(self.notes.len()) {
            let earlier = &mut self.notes[earlier];
            earlier.end = Some(now);
            if earlier.start < now {
                state.struck_again_at = Some(now);
            }
        }
        self.notes.push(FileNote {
            start: now,
            end: None,
            channel,
            key,
            velocity,
        });
    }

    fn off(&mut self, now: i64, channel: u8, key: u8) {
        let Some(state) = self.keys.get_mut(&(channel, key)) else {
            return;
        };
        if state.struck_again_at.take() == Some(now) {
            return;
        }
        if let Some(note) = state.sounding.take() {
            self.notes[note].end = Some(now);
        }
    }

    fn finish(self, track_end: i64, tick: impl Fn(i64) -> i64) -> Vec<Note> {
        let convert = |note: FileNote| {
            let start_tick = tick(note.start);
            Note {
                start_tick,
                length_ticks: (tick(note.end.unwrap_or(track_end)) - start_tick).max(1),
                note_number: i32::from(note.key),
                velocity: i32::from(note.velocity),
                channel: i32::from(note.channel) + 1,
            }
        };
        self.notes.into_iter().map(convert).collect()
    }
}
