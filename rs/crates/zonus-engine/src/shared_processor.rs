//! One device's processor in more than one set of tracks: what lets a rebuild keep a device's
//! instance (C++ `reconcileFx` keeps a node whose Device box stayed) although the runtime builds
//! its tracks anew.
//!
//! The old tracks keep running on the audio thread until the new ones replace them at a block's
//! start, so both sets name the processor for a while -- but only one set is ever processed, and only
//! on the audio thread: the handover is a swap inside the callback, and a set that came back is
//! dropped on the message thread without processing. The message thread holds a handle too, only to
//! keep the processor alive beside its instance; it never calls it.
//!
//! The processor keeps its own frame count, because a CLAP `steady_time` never goes backwards and a
//! new graph slot starts at zero.

use std::cell::UnsafeCell;
use std::sync::Arc;

use zonus_plugin_api::{PluginProcessor, ProcessIo, ProcessStatus};

struct Inner {
    processor: Box<dyn PluginProcessor>,
    steady: u64,
}

struct Cell(UnsafeCell<Inner>);

// SAFETY: the processor is `Send`; the cell is only ever entered from the audio thread, by one set
// of tracks at a time (see the module comment). The handles other threads hold only move it and
// drop it.
unsafe impl Send for Cell {}
// SAFETY: as above -- no two threads ever enter the cell at once.
unsafe impl Sync for Cell {}

/// A handle on a shared processor; every clone is the same processor.
#[derive(Clone)]
pub struct SharedProcessor(Arc<Cell>);

impl SharedProcessor {
    pub fn new(processor: Box<dyn PluginProcessor>) -> Self {
        Self(Arc::new(Cell(UnsafeCell::new(Inner {
            processor,
            steady: 0,
        }))))
    }

    /// `new` in place of the processor, which is returned: a panic's reactivation (a
    /// plug-in is deactivated and activated to silence it, which a `reset` does not always do).
    ///
    /// # Safety
    /// No set of tracks may enter the processor until this returns: the audio thread has been told
    /// to process no device and has said it will not (`Command::PauseDevices`).
    pub unsafe fn replace(&self, new: Box<dyn PluginProcessor>) -> Box<dyn PluginProcessor> {
        // SAFETY: the caller's contract: nothing else is inside the cell.
        let inner = unsafe { &mut *self.0.0.get() };
        std::mem::replace(&mut inner.processor, new)
    }

    /// How many handles there are (the playing tracks', the retiring ones', the message thread's).
    pub fn handles(&self) -> usize {
        Arc::strong_count(&self.0)
    }
}

impl PluginProcessor for SharedProcessor {
    fn process(&mut self, io: &mut ProcessIo<'_>) -> ProcessStatus {
        // SAFETY: only the audio thread processes, one set of tracks at a time.
        let inner = unsafe { &mut *self.0.0.get() };
        io.steady_time = inner.steady;
        let status = inner.processor.process(io);
        inner.steady += io.frames as u64;
        status
    }

    fn reset(&mut self) {
        // SAFETY: as in `process`; a reset runs on the audio thread too.
        let inner = unsafe { &mut *self.0.0.get() };
        inner.processor.reset();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicU64, Ordering};
    use zonus_plugin_api::{EventList, PortBuffers, PortBuffersMut, Transport};

    /// Records the steady time it was handed.
    struct Clock(Arc<AtomicU64>);
    impl PluginProcessor for Clock {
        fn process(&mut self, io: &mut ProcessIo<'_>) -> ProcessStatus {
            self.0.store(io.steady_time, Ordering::Relaxed);
            ProcessStatus::Continue
        }
        fn reset(&mut self) {}
    }

    fn run(p: &mut dyn PluginProcessor, slot_steady: u64, frames: usize) {
        let (events_in, mut events_out) =
            (EventList::with_capacity(1), EventList::with_capacity(1));
        let inputs: [PortBuffers; 0] = [];
        let mut outputs: [PortBuffersMut; 0] = [];
        let mut io = ProcessIo {
            frames,
            steady_time: slot_steady,
            transport: &Transport::default(),
            inputs: &inputs,
            outputs: &mut outputs,
            events_in: &events_in,
            events_out: &mut events_out,
        };
        p.process(&mut io);
    }

    #[test]
    fn its_steady_time_runs_on_across_the_slots_that_share_it() {
        let seen = Arc::new(AtomicU64::new(u64::MAX));
        let shared = SharedProcessor::new(Box::new(Clock(Arc::clone(&seen))));
        let mut old_slot = shared.clone();
        run(&mut old_slot, 0, 512);
        run(&mut old_slot, 512, 512);
        // A new graph slot starts counting at zero; the plugin must not see time go back.
        let mut new_slot = shared.clone();
        run(&mut new_slot, 0, 512);
        let t = seen.load(Ordering::Relaxed);
        assert_eq!(t, 1024, "the third block's steady time: {t}");
        assert_eq!(shared.handles(), 3);
    }
}
