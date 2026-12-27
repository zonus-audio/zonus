//! Musical time for MIDI in a block (the C++ `engine/MidiSchedule.h`): events at ticks, and the one
//! function that places a span of them at sample offsets inside a block. The tick conversions are the
//! model's (`tempo_map`).
//!
//! **The block is half-open**: an event exactly on a block boundary belongs to the block that STARTS
//! there. Wrong one way every such note plays twice; wrong the other it never plays.

use zonus_model::tempo_map::{PPQN, TempoMap, ticks_to_beats};
use zonus_plugin_api::{Event, EventKind, EventList};

/// A message at a position in musical time.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ScheduledEvent {
    pub tick: i64,
    pub kind: EventKind,
}

pub fn is_note_on(k: &EventKind) -> bool {
    matches!(k, EventKind::NoteOn { .. })
}

/// By tick, and an OFF before an ON at one tick, so two notes of one pitch butted end to end do not
/// have the second silenced by the first's end. For a stable sort.
pub fn scheduled_before(a: &ScheduledEvent, b: &ScheduledEvent) -> std::cmp::Ordering {
    a.tick
        .cmp(&b.tick)
        .then(is_note_on(&a.kind).cmp(&is_note_on(&b.kind)))
}

/// A note-on as an event: MIDI channel 1..16, velocity 1..127.
pub fn note_on(channel: i32, key: i32, velocity: i32) -> EventKind {
    EventKind::NoteOn {
        port: 0,
        channel: (channel.clamp(1, 16) - 1) as u8,
        key: key.clamp(0, 127) as u8,
        velocity: velocity.clamp(0, 127) as f32 / 127.0,
        note_id: -1,
    }
}

/// A note-off at velocity 0.
pub fn note_off(channel: i32, key: i32) -> EventKind {
    EventKind::NoteOff {
        port: 0,
        channel: (channel.clamp(1, 16) - 1) as u8,
        key: key.clamp(0, 127) as u8,
        velocity: 0.0,
        note_id: -1,
    }
}

/// A channel message of up to three bytes.
pub fn short_message(bytes: &[u8]) -> EventKind {
    let b = |i: usize| bytes.get(i).copied().unwrap_or(0);
    EventKind::Midi {
        port: 0,
        bytes: [b(0), b(1), b(2)],
    }
}

/// Every event of `events` (sorted by tick) landing in `start .. start + n`, into `dest` at its
/// offset in the block. Positions come from the tempo map; the range is binary-searched, so the cost
/// is the events in the block.
pub fn schedule_block(
    events: &[ScheduledEvent],
    map: &TempoMap,
    sample_rate: f64,
    start: i64,
    n: usize,
    dest: &mut EventList,
) {
    if events.is_empty() || n == 0 || sample_rate <= 0.0 {
        return;
    }
    let ppqn = f64::from(PPQN);
    let start_beat = map.time_to_beat(start as f64 / sample_rate);
    let end_beat = map.time_to_beat((start + n as i64) as f64 / sample_rate);
    let first = (start_beat * ppqn).ceil() as i64;
    let last = (end_beat * ppqn).ceil() as i64; // exclusive
    let lo = events.partition_point(|e| e.tick < first);
    for e in events[lo..].iter().take_while(|e| e.tick < last) {
        let sample = (map.beat_to_time(ticks_to_beats(e.tick)) * sample_rate).round() as i64;
        // Clamped: two conversions of one quantity can round an edge event a sample outside.
        let offset = (sample - start).clamp(0, n as i64 - 1) as u32;
        dest.push(Event {
            time: offset,
            kind: e.kind,
        });
    }
}

/// Sustain up then All Notes Off on every channel, at `offset`: the release stage plays out (not
/// All Sound Off), and a held pedal would otherwise make the instrument ignore the offs.
pub fn append_all_notes_off(dest: &mut EventList, offset: u32) {
    for ch in 0..16u8 {
        for bytes in [[0xb0 | ch, 64, 0], [0xb0 | ch, 123, 0]] {
            dest.push(Event {
                time: offset,
                kind: EventKind::Midi { port: 0, bytes },
            });
        }
    }
}
