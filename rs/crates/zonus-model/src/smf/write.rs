//! Writing: always type 1, a conductor track and one track per part.

use std::collections::HashMap;

use super::{MAX_VLQ, Song, Track, meta};
use crate::midi_clip::{ClipEvent, EventType};
use crate::tempo_map::PPQN;

/// Ticks stop here, so that every delta time fits its four bytes.
const LAST_TICK: i64 = MAX_VLQ as i64;

/// The parts that fit the header's track count beside the conductor.
const MAX_PARTS: usize = u16::MAX as usize - 1;

/// The order of messages at one tick.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Rank {
    NoteOff,
    Other,
    NoteOn,
}

struct Message {
    tick: i64,
    rank: Rank,
    bytes: Vec<u8>,
}

/// Writes the song as a Standard MIDI File of type 1.
pub fn write(song: &Song) -> Vec<u8> {
    let parts = &song.tracks[..song.tracks.len().min(MAX_PARTS)];
    let mut header = Vec::new();
    header.extend(1u16.to_be_bytes());
    header.extend((parts.len() as u16 + 1).to_be_bytes());
    header.extend((PPQN as u16).to_be_bytes());

    let mut out = Vec::new();
    push_chunk(&mut out, b"MThd", &header);
    push_chunk(&mut out, b"MTrk", &track_data(&song.name, conductor(song)));
    for part in parts {
        push_chunk(&mut out, b"MTrk", &track_data(&part.name, messages(part)));
    }
    out
}

/// The event as a channel message, its values clamped to MIDI's ranges.
pub fn event_bytes(e: &ClipEvent) -> Vec<u8> {
    let (a, b) = (seven_bits(e.a), seven_bits(e.b));
    match e.kind {
        EventType::Controller => vec![status(0xB0, e.channel), a, b],
        EventType::PitchBend => {
            let bend = e.b.clamp(0, 0x3FFF);
            let (low, high) = ((bend & 0x7F) as u8, (bend >> 7) as u8);
            vec![status(0xE0, e.channel), low, high]
        }
        EventType::ProgramChange => vec![status(0xC0, e.channel), a],
        EventType::ChannelPressure => vec![status(0xD0, e.channel), b],
        EventType::PolyPressure => vec![status(0xA0, e.channel), a, b],
    }
}

fn status(kind: u8, channel: i32) -> u8 {
    kind | (channel.clamp(1, 16) - 1) as u8
}

fn seven_bits(value: i32) -> u8 {
    value.clamp(0, 127) as u8
}

fn conductor(song: &Song) -> Vec<Message> {
    let mut out = Vec::new();
    let mut add = |tick, kind, data: &[u8]| {
        out.push(Message {
            tick,
            rank: Rank::Other,
            bytes: meta_bytes(kind, data),
        });
    };
    for change in &song.tempo {
        if change.bpm > 0.0 && change.bpm.is_finite() {
            let micros = (60_000_000.0 / change.bpm).round();
            let micros = micros.clamp(1.0, f64::from(0xFF_FFFF)) as u32;
            add(change.tick, meta::TEMPO, &micros.to_be_bytes()[1..]);
        }
    }
    for change in &song.meter {
        let sig = change.sig.normalised();
        let power = sig.denominator.ilog2() as u8;
        // A metronome click per beat, in MIDI clocks (24 per quarter note), and the usual eight
        // 32nd notes per quarter.
        let clocks = (96u32 >> power).max(1) as u8;
        let numerator = sig.numerator.min(255) as u8;
        let data = [numerator, power, clocks, 8];
        add(change.tick, meta::TIME_SIGNATURE, &data);
    }
    for marker in &song.markers {
        add(marker.tick, meta::MARKER, text_bytes(&marker.name));
    }
    out
}

fn messages(part: &Track) -> Vec<Message> {
    let mut notes: Vec<_> = part.notes.iter().collect();
    notes.sort_by_key(|n| n.start_tick);

    let mut ons = Vec::with_capacity(notes.len());
    let mut out = Vec::with_capacity(notes.len() * 2 + part.events.len());
    let mut next_strike = HashMap::new();
    for note in notes.into_iter().rev() {
        let start = note.start_tick.clamp(0, LAST_TICK - 1);
        let end = note.start_tick.saturating_add(note.length_ticks);
        let key = seven_bits(note.note_number);
        let on = status(0x90, note.channel);
        // One key can hold one note: the later strike ends the earlier note, or else the earlier
        // one's note-off would cut the later note short.
        let limit = next_strike.insert((on, key), start).unwrap_or(LAST_TICK);
        let end = end.clamp(start + 1, LAST_TICK).min(limit);
        // Struck twice at one tick, the key has the last note's note-off alone.
        if end > start {
            out.push(Message {
                tick: end,
                rank: Rank::NoteOff,
                bytes: vec![status(0x80, note.channel), key, 64],
            });
        }
        ons.push(Message {
            tick: start,
            rank: Rank::NoteOn,
            bytes: vec![on, key, note.velocity.clamp(1, 127) as u8],
        });
    }
    out.extend(part.events.iter().map(|e| Message {
        tick: e.tick,
        rank: Rank::Other,
        bytes: event_bytes(e),
    }));
    out.extend(ons.into_iter().rev());
    out
}

/// A track chunk's content: the name, the messages in time order and the end of the track.
fn track_data(name: &str, mut messages: Vec<Message>) -> Vec<u8> {
    for message in &mut messages {
        message.tick = message.tick.clamp(0, LAST_TICK);
    }
    messages.sort_by_key(|m| (m.tick, m.rank));

    let mut out = Vec::new();
    if !name.is_empty() {
        out.push(0);
        out.extend(meta_bytes(meta::TRACK_NAME, text_bytes(name)));
    }
    let mut now = 0;
    for message in &messages {
        push_vlq(&mut out, (message.tick - now) as u32);
        out.extend(&message.bytes);
        now = message.tick;
    }
    out.push(0);
    out.extend(meta_bytes(meta::END_OF_TRACK, &[]));
    out
}

fn text_bytes(text: &str) -> &[u8] {
    &text.as_bytes()[..text.floor_char_boundary(MAX_VLQ as usize)]
}

fn meta_bytes(kind: u8, data: &[u8]) -> Vec<u8> {
    let mut out = vec![0xFF, kind];
    push_vlq(&mut out, data.len() as u32);
    out.extend(data);
    out
}

fn push_vlq(out: &mut Vec<u8>, value: u32) {
    for shift in [21, 14, 7] {
        if value >> shift > 0 {
            out.push((value >> shift) as u8 | 0x80);
        }
    }
    out.push((value & 0x7F) as u8);
}

fn push_chunk(out: &mut Vec<u8>, id: &[u8; 4], data: &[u8]) {
    out.extend(id);
    out.extend((data.len() as u32).to_be_bytes());
    out.extend(data);
}
