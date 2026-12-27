//! The engine's MIDI input (the sources half of the C++ `AudioEngineMidi`): every port and every
//! virtual source (the on-screen keyboard, the control surface) is a source with an index; a track
//! listens to one by name, or to all.
//!
//! A port's handler runs on the backend's MIDI thread (which may be real-time) and only copies the
//! message into its source's lock-free queue. At block start the engine moves each queue into that
//! source's block, placing every event by its host time:
//! what arrived during the last block's span is spread across this block in the same proportions,
//! so a performance keeps its timing one block late rather than bunching at sample 0.
//!
//! The source slots are allocated once with the engine; opening a source hands its queue's
//! reading end to the audio thread through the command ring.

use zonus_io_api::{MidiEvent, MidiInputHandler};
use zonus_plugin_api::{Event, EventKind, EventList};

use crate::fx_graph::EVENT_CAPACITY;
use crate::track::Track;

/// How many sources the engine has room for.
pub const MAX_MIDI_SOURCES: usize = 32;
/// Messages a source can hold between two blocks.
const QUEUE: usize = 1024;

/// One short message, as it arrived. SysEx is not carried: a clip cannot hold it and no chain here
/// takes it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Received {
    pub host_time_ns: u64,
    pub bytes: [u8; 3],
}

/// The writing end of a source's queue: a port's handler, or the handle for a virtual source.
pub struct MidiSourceTx {
    tx: rtrb::Producer<Received>,
}

impl MidiSourceTx {
    /// Queue one message (anything longer than three bytes is SysEx, and dropped).
    pub fn push(&mut self, host_time_ns: u64, bytes: &[u8]) -> bool {
        if bytes.is_empty() || bytes.len() > 3 || bytes[0] == 0xf0 {
            return false;
        }
        let mut b = [0u8; 3];
        b[..bytes.len()].copy_from_slice(bytes);
        self.tx
            .push(Received {
                host_time_ns,
                bytes: b,
            })
            .is_ok()
    }
}

impl MidiInputHandler for MidiSourceTx {
    fn receive(&mut self, event: MidiEvent<'_>) {
        self.push(event.host_time_ns, event.bytes);
    }
}

/// The reading end, handed to the audio thread.
pub struct MidiSourceRx {
    rx: rtrb::Consumer<Received>,
}

/// A new source's two ends. Allocates: message thread.
pub fn midi_source() -> (MidiSourceTx, Box<MidiSourceRx>) {
    let (tx, rx) = rtrb::RingBuffer::new(QUEUE);
    (MidiSourceTx { tx }, Box::new(MidiSourceRx { rx }))
}

/// The audio thread's sources: a queue per slot and the block it was turned into.
pub struct MidiSources {
    queues: Vec<Option<Box<MidiSourceRx>>>,
    blocks: Vec<EventList>,
    /// The host time of the last block's start; 0 before the first.
    last_block_ns: u64,
}

impl Default for MidiSources {
    fn default() -> Self {
        Self {
            queues: (0..MAX_MIDI_SOURCES).map(|_| None).collect(),
            blocks: (0..MAX_MIDI_SOURCES)
                .map(|_| EventList::with_capacity(EVENT_CAPACITY))
                .collect(),
            last_block_ns: 0,
        }
    }
}

fn kind_of(bytes: [u8; 3]) -> EventKind {
    let (status, channel) = (bytes[0] & 0xf0, bytes[0] & 0x0f);
    match status {
        0x90 if bytes[2] > 0 => EventKind::NoteOn {
            port: 0,
            channel,
            key: bytes[1],
            velocity: f32::from(bytes[2]) / 127.0,
            note_id: -1,
        },
        0x80 | 0x90 => EventKind::NoteOff {
            port: 0,
            channel,
            key: bytes[1],
            velocity: f32::from(bytes[2]) / 127.0,
            note_id: -1,
        },
        _ => EventKind::Midi { port: 0, bytes },
    }
}

impl MidiSources {
    /// Audio thread: put `rx` in `slot`, handing back what was there.
    pub(crate) fn install(
        &mut self,
        slot: usize,
        rx: Box<MidiSourceRx>,
    ) -> Option<Box<MidiSourceRx>> {
        self.queues.get_mut(slot).and_then(|q| q.replace(rx))
    }

    /// Audio thread, once per block: every queue into its block of `n` samples at `rate`, starting
    /// at host time `now_ns`.
    pub(crate) fn collect(&mut self, now_ns: u64, n: usize, rate: f64) {
        let elapsed = now_ns.saturating_sub(self.last_block_ns);
        let first = self.last_block_ns == 0;
        self.last_block_ns = now_ns;
        let span = if first {
            n as f64
        } else {
            (elapsed as f64 * rate / 1.0e9).max(1.0)
        };
        for (q, block) in self.queues.iter_mut().zip(&mut self.blocks) {
            block.clear();
            let Some(q) = q.as_deref_mut() else {
                continue;
            };
            while let Ok(e) = q.rx.pop() {
                // How far back from now it arrived, in samples, scaled from the span since the last
                // block onto this block: arrived just now, the block's end; a block ago, its start.
                let ago = now_ns.saturating_sub(e.host_time_ns) as f64 * rate / 1.0e9;
                let pos = ((span - ago) / span * n as f64).floor();
                let time = pos.clamp(0.0, n.saturating_sub(1) as f64) as u32;
                block.push(Event {
                    time,
                    kind: kind_of(e.bytes),
                });
            }
            block.sort_by_time();
        }
    }

    /// What `track` hears this block: every source it wants (routed, and armed or monitoring).
    pub(crate) fn fill_for(&self, track: &Track, dest: &mut EventList) {
        fill_from(&self.blocks, track, dest);
    }

    /// This block's events, by source: what `fill_from` reads, shareable between the tasks.
    pub(crate) fn blocks(&self) -> &[EventList] {
        &self.blocks
    }

    /// A lane bound to a controller hears it from the track's ROUTING, arm and monitoring aside, and
    /// ahead of the automation resolve, so the move applies in the block it arrived in.
    pub(crate) fn capture_ccs_for(&self, track: &Track) {
        for (i, block) in self.blocks.iter().enumerate() {
            if block.is_empty() || !track.listens_to_midi_from(i as i32) {
                continue;
            }
            for e in block.as_slice() {
                if let EventKind::Midi { bytes, .. } = e.kind
                    && bytes[0] & 0xf0 == 0xb0
                {
                    track.capture_incoming_cc(i32::from(bytes[1]), i32::from(bytes[2]));
                }
            }
        }
    }
}

/// What `track` hears of `blocks` (this block's events, by source): every source it wants (routed,
/// and armed or monitoring).
pub(crate) fn fill_from(blocks: &[EventList], track: &Track, dest: &mut EventList) {
    for (i, block) in blocks.iter().enumerate() {
        if !block.is_empty() && track.wants_midi_from(i as i32) {
            for e in block.as_slice() {
                dest.push(*e);
            }
        }
    }
    dest.sort_by_time();
}
