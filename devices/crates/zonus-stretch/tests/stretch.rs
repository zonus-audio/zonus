//! The pitch engine's tests: the C++ `Tests_SpectralShifter` and the shifter checks of
//! `Tests_RtSafety` ported (`shifter.rs`), the class B criteria against the frozen C++ engine
//! (`criteria.rs`), the bank (`bank.rs`), and an optional sample-by-sample comparison with the C++
//! engine's own output (`cpp_reference.rs`, when `ZONUS_STRETCH_CPP_DIR` names its dumps).

// The pitch tracker the C++ test measures with (`device::dsp::PitchTracker`), as zonus-devices
// ported it. Compiled in by path rather than depended on: zonus-devices depends on this crate.
#[allow(dead_code)]
#[path = "../../zonus-devices/src/pitch_tracker.rs"]
mod pitch_tracker;

#[path = "stretch/bank.rs"]
mod bank;
#[path = "stretch/cpp_reference.rs"]
mod cpp_reference;
#[path = "stretch/criteria.rs"]
mod criteria;
#[path = "stretch/shifter.rs"]
mod shifter;
#[path = "stretch/signals.rs"]
mod signals;

use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;

thread_local! {
    static ARMED: Cell<bool> = const { Cell::new(false) };
    static COUNT: Cell<u64> = const { Cell::new(0) };
}

/// The system allocator, counting what the calling thread asks of it while armed.
struct Counting;

fn note() {
    if ARMED.try_with(Cell::get).unwrap_or(false) {
        let _ = COUNT.try_with(|c| c.set(c.get() + 1));
    }
}

// SAFETY: every call is forwarded to `System` unchanged; the count touches only const-initialised
// thread-locals, which do not allocate.
unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        note();
        // SAFETY: the caller's contract, passed through.
        unsafe { System.alloc(layout) }
    }
    unsafe fn alloc_zeroed(&self, layout: Layout) -> *mut u8 {
        note();
        // SAFETY: as above.
        unsafe { System.alloc_zeroed(layout) }
    }
    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        note();
        // SAFETY: as above.
        unsafe { System.dealloc(ptr, layout) }
    }
    unsafe fn realloc(&self, ptr: *mut u8, layout: Layout, new_size: usize) -> *mut u8 {
        note();
        // SAFETY: as above.
        unsafe { System.realloc(ptr, layout, new_size) }
    }
}

#[global_allocator]
static ALLOCATOR: Counting = Counting;

/// How many allocations, reallocations and frees `f` makes on this thread.
pub fn count_allocations(f: impl FnOnce()) -> u64 {
    let before = COUNT.with(Cell::get);
    ARMED.with(|a| a.set(true));
    f();
    ARMED.with(|a| a.set(false));
    COUNT.with(Cell::get) - before
}
