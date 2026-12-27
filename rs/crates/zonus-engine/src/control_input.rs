//! The MIDI-thread half of the control surface (the C++ `engine/ControlInput.h`): which addresses
//! it has claimed, and the queue carrying the claimed messages to the message thread.
//!
//! A mapped message must be WITHHELD from the tracks -- a CC 7 on a fader that also reached the
//! chain would move the fader and turn a hosted synth down -- and the withholding happens on the
//! port's MIDI thread while the message thread may be editing a mapping. So the claim table is a
//! lock-free bitmap (one bit per kind, channel and number; the worst a race does is route ONE
//! message by the previous table) and the hand-off a lock-free queue per port. The gate is per
//! MESSAGE, never per device: one port carries a keyboard's notes and its faders, so the mod wheel
//! keeps working until it is mapped. The key is the model's (`control_surface::claim_key_of`), so
//! the claims published and the messages tested cannot disagree.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicUsize, Ordering};

use arc_swap::ArcSwapOption;
use zonus_io_api::{MidiEvent, MidiInputHandler};
use zonus_model::control_surface::{CLAIM_KEYS, claim_key_of};

use crate::midi_input::{MAX_MIDI_SOURCES, MidiSourceTx};

/// Messages a port's queue holds between two wake-ups: half a second of a saturated cable.
const QUEUE: usize = 512;

/// Who the MIDI thread wakes when something arrives (C++: an `AsyncUpdater`; a transport button
/// answering a frame late feels late, so this is no poll). It runs on the MIDI thread: post, do
/// not work.
pub type ControlWaker = Box<dyn Fn() + Send + Sync>;

/// One bit per claim key.
pub struct ClaimSet {
    words: Vec<AtomicU32>,
}

impl Default for ClaimSet {
    fn default() -> Self {
        Self {
            words: (0..CLAIM_KEYS.div_ceil(32))
                .map(|_| AtomicU32::new(0))
                .collect(),
        }
    }
}

impl ClaimSet {
    pub fn clear(&self) {
        for w in &self.words {
            w.store(0, Ordering::Relaxed);
        }
    }
    pub fn set(&self, key: i32, claimed: bool) {
        if key < 0 || key as usize >= CLAIM_KEYS {
            return;
        }
        let bit = 1u32 << (key & 31);
        let w = &self.words[(key >> 5) as usize];
        if claimed {
            w.fetch_or(bit, Ordering::Relaxed);
        } else {
            w.fetch_and(!bit, Ordering::Relaxed);
        }
    }
    pub fn is_claimed(&self, key: i32) -> bool {
        key >= 0
            && (key as usize) < CLAIM_KEYS
            && self.words[(key >> 5) as usize].load(Ordering::Relaxed) & (1u32 << (key & 31)) != 0
    }
}

/// What the ports and the message thread share.
pub(crate) struct Shared {
    claims: Vec<ClaimSet>,
    monitoring: AtomicBool,
    dropped: AtomicUsize,
    waker: ArcSwapOption<ControlWaker>,
}

/// A message that reached the surface, and the source slot it came from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ControlEntry {
    pub source: usize,
    pub bytes: [u8; 3],
}

/// The message thread's side: the claims it publishes and the queues it drains.
pub struct ControlInput {
    shared: Arc<Shared>,
    queues: Vec<(usize, rtrb::Consumer<[u8; 3]>)>,
}

impl Default for ControlInput {
    fn default() -> Self {
        Self {
            shared: Arc::new(Shared {
                claims: (0..MAX_MIDI_SOURCES).map(|_| ClaimSet::default()).collect(),
                monitoring: AtomicBool::new(false),
                dropped: AtomicUsize::new(0),
                waker: ArcSwapOption::empty(),
            }),
            queues: Vec::new(),
        }
    }
}

impl ControlInput {
    /// A port's gate: what its handler becomes, claiming before the source hears anything. Its
    /// queue replaces any earlier one of the same slot (a port opened again). Message thread.
    pub(crate) fn gate(&mut self, slot: usize, inner: MidiSourceTx) -> ControlGate {
        let (tx, rx) = rtrb::RingBuffer::new(QUEUE);
        self.queues.retain(|(s, _)| *s != slot);
        self.queues.push((slot, rx));
        ControlGate {
            inner,
            slot,
            shared: Arc::clone(&self.shared),
            queue: tx,
        }
    }

    pub fn claim(&self, slot: usize, key: i32, claimed: bool) {
        if let Some(c) = self.shared.claims.get(slot) {
            c.set(key, claimed);
        }
    }
    pub fn clear_claims(&self) {
        for c in &self.shared.claims {
            c.clear();
        }
    }
    pub fn is_claimed(&self, slot: usize, key: i32) -> bool {
        self.shared
            .claims
            .get(slot)
            .is_some_and(|c| c.is_claimed(key))
    }
    /// With monitoring on, every mappable message is queued as well, claimed or not, so the learn
    /// panel sees what arrives without that changing where it goes.
    pub fn set_monitoring(&self, on: bool) {
        self.shared.monitoring.store(on, Ordering::Relaxed);
    }
    pub fn is_monitoring(&self) -> bool {
        self.shared.monitoring.load(Ordering::Relaxed)
    }
    pub fn set_waker(&self, waker: Option<ControlWaker>) {
        self.shared.waker.store(waker.map(Arc::new));
    }
    /// The next message that arrived, oldest port first; drain it dry per wake-up.
    pub fn pop(&mut self) -> Option<ControlEntry> {
        self.queues.iter_mut().find_map(|(slot, rx)| {
            rx.pop().ok().map(|bytes| ControlEntry {
                source: *slot,
                bytes,
            })
        })
    }
    /// Messages a full queue threw away since last asked (the NEWEST: a single-producer queue's
    /// writer cannot drop the oldest). Reported, not silent.
    pub fn take_dropped(&self) -> usize {
        self.shared.dropped.swap(0, Ordering::Relaxed)
    }
}

/// A port's handler with the surface in front of it.
pub(crate) struct ControlGate {
    inner: MidiSourceTx,
    slot: usize,
    shared: Arc<Shared>,
    queue: rtrb::Producer<[u8; 3]>,
}

impl ControlGate {
    /// MIDI THREAD. True when the message was claimed, and so is withheld from the tracks.
    fn consume(&mut self, bytes: &[u8]) -> bool {
        let key = claim_key_of(bytes);
        if key < 0 {
            return false;
        }
        let claimed = self
            .shared
            .claims
            .get(self.slot)
            .is_some_and(|c| c.is_claimed(key));
        if claimed || self.shared.monitoring.load(Ordering::Relaxed) {
            let mut b = [0u8; 3];
            let n = bytes.len().min(3);
            b[..n].copy_from_slice(&bytes[..n]);
            if self.queue.push(b).is_err() {
                self.shared.dropped.fetch_add(1, Ordering::Relaxed);
            }
            if let Some(w) = self.shared.waker.load().as_ref() {
                w();
            }
        }
        claimed
    }
}

impl MidiInputHandler for ControlGate {
    fn receive(&mut self, event: MidiEvent<'_>) {
        if !self.consume(event.bytes) {
            self.inner.receive(event);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::ClaimSet;
    use zonus_model::control_surface::claim_key_of;

    #[test]
    fn the_bitmap_claims_one_bit_and_clears() {
        let c = ClaimSet::default();
        let key = claim_key_of(&[0xb0, 7, 0]);
        assert!(!c.is_claimed(key), "nothing claimed to begin with");
        c.set(key, true);
        assert!(c.is_claimed(key));
        assert!(
            !c.is_claimed(claim_key_of(&[0xb0, 8, 0])),
            "a neighbouring bit is not the same bit"
        );
        c.set(key, false);
        assert!(!c.is_claimed(key), "released");
        c.set(key, true);
        c.clear();
        assert!(!c.is_claimed(key) && !c.is_claimed(-1));
    }
}
