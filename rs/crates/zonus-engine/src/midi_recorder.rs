//! What arrived on a track's MIDI input while it was recording, stamped with where on the timeline
//! it arrived (the C++ `engine/MidiRecorder`).
//!
//! Raw messages, not notes: pairing ons with offs has rules (a note held at the stop is closed, one
//! that ended in the count-in is dropped) that need the whole take, so they are `midi_take.rs`'s,
//! on the message thread. Written by the audio thread and read by the message thread lock-free, as
//! `RecordPeaks` is: the writer only appends and publishes the count with a release store. Timeline
//! SAMPLES, not ticks: converting per event would put a tempo-map lookup in the callback.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicI64, AtomicU32, AtomicUsize, Ordering};

use zonus_plugin_api::{EventKind, EventList};

use crate::types::SampleCount;

/// About an hour at ten events a second. Allocated with the take, so `push` never allocates.
pub const DEFAULT_CAPACITY: usize = 1 << 16;

/// One captured message.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RecordedEvent {
    pub timeline_sample: SampleCount,
    pub status: u8,
    pub data1: u8,
    pub data2: u8,
}

#[derive(Debug)]
struct Shared {
    at: Vec<AtomicI64>,
    bytes: Vec<AtomicU32>,
    count: AtomicUsize,
    overflowed: AtomicBool,
}

/// The audio thread's end.
pub struct MidiRecorderInput {
    shared: Arc<Shared>,
}

/// The message thread's end.
#[derive(Clone)]
pub struct MidiRecorder {
    shared: Arc<Shared>,
}

/// A take of `capacity` events. Allocates: message thread.
pub fn midi_recorder(capacity: usize) -> (MidiRecorder, MidiRecorderInput) {
    let cap = capacity.max(1);
    let shared = Arc::new(Shared {
        at: (0..cap).map(|_| AtomicI64::new(0)).collect(),
        bytes: (0..cap).map(|_| AtomicU32::new(0)).collect(),
        count: AtomicUsize::new(0),
        overflowed: AtomicBool::new(false),
    });
    (
        MidiRecorder {
            shared: Arc::clone(&shared),
        },
        MidiRecorderInput { shared },
    )
}

/// Only what a clip can hold: notes, controllers, pitch bend, the pressures, program changes. A
/// clock or active sensing is not part of the performance.
fn keep(status: u8) -> bool {
    matches!(
        status & 0xf0,
        0x80 | 0x90 | 0xa0 | 0xb0 | 0xc0 | 0xd0 | 0xe0
    )
}

fn bytes_of(kind: &EventKind) -> Option<[u8; 3]> {
    match *kind {
        EventKind::NoteOn {
            channel,
            key,
            velocity,
            ..
        } => Some([
            0x90 | channel,
            key,
            (velocity * 127.0).round().clamp(1.0, 127.0) as u8,
        ]),
        EventKind::NoteOff {
            channel,
            key,
            velocity,
            ..
        } => Some([
            0x80 | channel,
            key,
            (velocity * 127.0).round().clamp(0.0, 127.0) as u8,
        ]),
        EventKind::Midi { bytes, .. } => Some(bytes),
        _ => None,
    }
}

impl MidiRecorderInput {
    /// AUDIO THREAD. `block_start` is the timeline position of the block's sample 0. Full keeps the
    /// EARLIEST events and drops the rest: a take missing its beginning is unrecognisable.
    pub fn push(&mut self, events: &EventList, block_start: SampleCount) {
        let s = &*self.shared;
        for e in events.as_slice() {
            let Some(b) = bytes_of(&e.kind).filter(|b| keep(b[0])) else {
                continue;
            };
            let n = s.count.load(Ordering::Relaxed);
            if n >= s.at.len() {
                s.overflowed.store(true, Ordering::Release);
                return;
            }
            s.at[n].store(block_start + i64::from(e.time), Ordering::Relaxed);
            s.bytes[n].store(u32::from_le_bytes([b[0], b[1], b[2], 0]), Ordering::Relaxed);
            s.count.store(n + 1, Ordering::Release); // publishes the event written above
        }
    }
}

impl MidiRecorder {
    pub fn len(&self) -> usize {
        self.shared.count.load(Ordering::Acquire)
    }
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }
    pub fn overflowed(&self) -> bool {
        self.shared.overflowed.load(Ordering::Acquire)
    }
    /// Everything captured so far, in the order it arrived (a take draws itself as it grows).
    pub fn events(&self) -> Vec<RecordedEvent> {
        let s = &*self.shared;
        (0..self.len())
            .map(|i| {
                let [status, data1, data2, _] = s.bytes[i].load(Ordering::Relaxed).to_le_bytes();
                RecordedEvent {
                    timeline_sample: s.at[i].load(Ordering::Relaxed),
                    status,
                    data1,
                    data2,
                }
            })
            .collect()
    }
}
