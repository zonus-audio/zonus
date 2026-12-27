//! What the audio thread captured, turned into what a clip holds (the C++ `engine/MidiTakeToClip`):
//! raw messages in timeline samples become notes with lengths, in timeline ticks.
//!
//! Pure, so every rule that can lose or invent a note is testable on its own. Three of them, each a
//! way to a stuck or a phantom note:
//! - a note still held when the recording stops is CLOSED at the stop, not dropped;
//! - a second note-on for a key already down closes the first;
//! - the count-in follows playback's rule: a note that ENDED before the record point is dropped,
//!   one still sounding at it is kept and clipped to start there (a note has no head to hide).

use std::collections::BTreeMap;

use zonus_model::midi_clip::{ClipEvent, EventType, MidiClip, Note};

use crate::midi_recorder::RecordedEvent;
use crate::types::SampleCount;

/// The shortest note produced: one tick says "something was played here", which is true, where a
/// zero length would draw and play as nothing.
pub const MIN_NOTE_TICKS: i64 = 1;

/// A take: notes and events in TIMELINE ticks.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Take {
    pub notes: Vec<Note>,
    pub events: Vec<ClipEvent>,
}

impl Take {
    pub fn is_empty(&self) -> bool {
        self.notes.is_empty() && self.events.is_empty()
    }
}

/// What the take may contain: the record point and where everything is closed (the stop, or the
/// punch-out), and the loop when looping -- a jump back at its end is how a wrap shows, and a note
/// held across it is closed at the loop's end, as at a stop.
#[derive(Clone, Copy, Debug, Default)]
pub struct Bounds {
    pub record_start: SampleCount,
    pub record_end: SampleCount,
    /// `loop_end <= loop_start`: not looping.
    pub loop_start: SampleCount,
    pub loop_end: SampleCount,
}

impl Bounds {
    pub fn is_looping(&self) -> bool {
        self.loop_end > self.loop_start
    }
}

/// The state events: everything but poly pressure, which belongs to a note no longer sounding.
fn is_state(e: &ClipEvent) -> bool {
    e.kind != EventType::PolyPressure
}

fn channel_of(status: u8) -> i32 {
    i32::from(status & 0x0f) + 1
}

/// The take from `captured`, through `to_ticks` (the one timeline conversion, passed in so a test
/// can use a straight line).
pub fn build(
    captured: &[RecordedEvent],
    bounds: Bounds,
    to_ticks: &dyn Fn(SampleCount) -> i64,
) -> Take {
    let record_start = bounds.record_start;
    let record_end = bounds.record_start.max(bounds.record_end);
    let mut take = Take::default();
    let mut spans: Vec<(SampleCount, SampleCount)> = Vec::new();
    let mut open: BTreeMap<i32, usize> = BTreeMap::new(); // channel * 128 + key -> its note
    // The last state event of each kind before the record point, pinned to it: a take started with
    // the pedal down must have the pedal in it.
    let mut pre_roll: BTreeMap<i32, ClipEvent> = BTreeMap::new();
    let mut previous = SampleCount::MIN;

    fn close(
        open: &mut BTreeMap<i32, usize>,
        spans: &mut [(SampleCount, SampleCount)],
        key: i32,
        at: SampleCount,
    ) {
        // An off with no on: the note began before the recording did.
        if let Some(i) = open.remove(&key) {
            spans[i].1 = at;
        }
    }

    for e in captured {
        let at = e.timeline_sample.min(record_end);
        // A timestamp going BACKWARDS is the loop wrap: everything held ends at the loop's end.
        if bounds.is_looping() && e.timeline_sample < previous {
            let close_at = bounds.loop_end.min(record_end);
            let keys: Vec<i32> = open.keys().copied().collect();
            for k in keys {
                close(&mut open, &mut spans, k, close_at);
            }
        }
        previous = e.timeline_sample;

        let status = e.status & 0xf0;
        let is_on = status == 0x90 && e.data2 > 0;
        let is_off = status == 0x80 || (status == 0x90 && e.data2 == 0);
        if e.timeline_sample > record_end && !is_off {
            continue; // past the punch-out; an OFF still closes what is open
        }
        let channel = channel_of(e.status).clamp(1, 16);
        if is_on || is_off {
            let key = channel * 128 + i32::from(e.data1);
            close(&mut open, &mut spans, key, at); // an off, or a re-strike ending the last one
            if is_on {
                open.insert(key, spans.len());
                spans.push((at, at)); // closed below, or at the stop
                take.notes.push(Note {
                    start_tick: 0,
                    length_ticks: 0,
                    note_number: i32::from(e.data1),
                    velocity: i32::from(e.data2).clamp(1, 127),
                    channel,
                });
            }
            continue;
        }

        let (kind, a, b) = match status {
            0xb0 => (
                EventType::Controller,
                i32::from(e.data1),
                i32::from(e.data2),
            ),
            0xe0 => (
                EventType::PitchBend,
                0,
                i32::from(e.data1) | (i32::from(e.data2) << 7),
            ),
            0xc0 => (EventType::ProgramChange, i32::from(e.data1), 0),
            0xd0 => (EventType::ChannelPressure, 0, i32::from(e.data1)),
            0xa0 => (
                EventType::PolyPressure,
                i32::from(e.data1),
                i32::from(e.data2),
            ),
            _ => continue,
        };
        let mut ce = ClipEvent {
            tick: 0,
            kind,
            channel,
            a,
            b,
        };
        if at < record_start {
            if is_state(&ce) {
                // One slot per thing that HAS a state: a CC per number, the rest per channel.
                let slot = kind as i32 * 100_000
                    + channel * 1000
                    + if kind == EventType::Controller { a } else { 0 };
                ce.tick = to_ticks(record_start);
                pre_roll.insert(slot, ce);
            }
            continue;
        }
        ce.tick = to_ticks(at);
        take.events.push(ce);
    }

    for i in open.into_values() {
        spans[i].1 = record_end; // still held at the end: closed there, never left dangling
    }

    // The count-in rule, in SAMPLES and only then in ticks: whether a note was still sounding must
    // not depend on the conversion's rounding.
    let mut kept: Vec<Note> = Vec::with_capacity(take.notes.len());
    for (n, (from, to)) in take.notes.iter().zip(spans) {
        let to = to.min(record_end);
        if to <= record_start || from >= record_end {
            continue; // ended in the count-in, or began after the punch-out
        }
        let from = from.max(record_start);
        let mut n = *n;
        n.start_tick = to_ticks(from);
        n.length_ticks = MIN_NOTE_TICKS.max(to_ticks(to) - n.start_tick);
        kept.push(n);
    }
    kept.sort_by_key(|n| n.start_tick);
    take.notes = kept;
    take.events.extend(pre_roll.into_values());
    take.events.sort_by_key(|e| e.tick);
    take
}

/// A new clip for `take` at `timeline_start_tick`, its window covering the whole take (and at least
/// `min_length_ticks`): a note outside the window does not sound, and recording something and not
/// hearing it back must never happen.
pub fn make_clip(
    take: &Take,
    timeline_start_tick: i64,
    min_length_ticks: i64,
    name: &str,
) -> MidiClip {
    let mut clip = MidiClip::default();
    clip.name = name.to_string();
    clip.timeline_start_tick = timeline_start_tick;
    clip.window_offset_tick = 0;
    let mut end = min_length_ticks;
    for n in &take.notes {
        let start = n.start_tick - timeline_start_tick;
        clip.add_note(Note {
            start_tick: start,
            ..*n
        });
        end = end.max(start + n.length_ticks);
    }
    for e in &take.events {
        let tick = (e.tick - timeline_start_tick).max(0);
        clip.add_event(ClipEvent { tick, ..*e });
        end = end.max(tick);
    }
    clip.window_length_ticks = MIN_NOTE_TICKS.max(end);
    clip
}

/// OVERDUB: `take` merged into `clip`, each note rebased through the clip's placement, and the
/// window GROWN to cover what was played (a note past the window would be stored and silent).
pub fn merge_into(clip: &mut MidiClip, take: &Take) {
    let base = clip.window_offset_tick - clip.timeline_start_tick;
    let mut end = clip.window_end_tick();
    for n in &take.notes {
        let start = n.start_tick + base;
        clip.add_note(Note {
            start_tick: start,
            ..*n
        });
        end = end.max(start + n.length_ticks);
    }
    for e in &take.events {
        let tick = e.tick + base;
        clip.add_event(ClipEvent { tick, ..*e });
        end = end.max(tick);
    }
    clip.window_length_ticks = MIN_NOTE_TICKS.max(end - clip.window_offset_tick);
}
