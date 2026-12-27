//! The debug allocation guard: an allocator that counts every
//! allocation, reallocation and free made on a thread while it is marked real-time.
//!
//! A test binary (and later a debug app) installs it as its global allocator:
//!
//! ```ignore
//! #[global_allocator]
//! static GUARD: zonus_engine::rt_guard::RtGuardAlloc = zonus_engine::rt_guard::RtGuardAlloc;
//! ```
//!
//! and the engine's callback marks its thread for the length of each block (`RtScope`). It counts
//! rather than panics: an allocator must not unwind, and a panic message is itself an allocation.
//! A test asserts that `violations()` did not move. Without the allocator installed the scope costs
//! a thread-local write and counts nothing.
//!
//! With the `rtsan` feature (and `RTSAN_ENABLE=1` at build time, macOS and Linux) the same scopes are
//! RealtimeSanitizer's real-time regions too: it sees what the guard cannot -- locks, blocking
//! system calls, and allocations made below Rust's allocator -- and aborts on the first one.

use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;
use std::sync::atomic::{AtomicUsize, Ordering};

thread_local! {
    static REAL_TIME: Cell<bool> = const { Cell::new(false) };
    static THREAD_VIOLATIONS: Cell<usize> = const { Cell::new(0) };
}

static VIOLATIONS: AtomicUsize = AtomicUsize::new(0);

/// How many allocations, reallocations and frees ran on a thread marked real-time, ever, on any
/// thread (a device's callback runs on its own).
pub fn violations() -> usize {
    VIOLATIONS.load(Ordering::Relaxed)
}

/// The same, on the calling thread only: what a test that drives a callback itself measures,
/// unaffected by tests running beside it.
pub fn thread_violations() -> usize {
    THREAD_VIOLATIONS.try_with(Cell::get).unwrap_or(0)
}

fn check() {
    // `try_with`: the allocator runs during thread teardown too, after the flag is gone.
    if REAL_TIME.try_with(Cell::get).unwrap_or(false) {
        VIOLATIONS.fetch_add(1, Ordering::Relaxed);
        let _ = THREAD_VIOLATIONS.try_with(|c| c.set(c.get() + 1));
    }
}

/// The system allocator, counting what a real-time thread asks of it.
pub struct RtGuardAlloc;

// SAFETY: every call is forwarded to `System` unchanged; the check touches only a thread-local
// `Cell<bool>` (const-initialised, no destructor) and an atomic, neither of which allocates.
unsafe impl GlobalAlloc for RtGuardAlloc {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        check();
        // SAFETY: the caller's contract, passed through.
        unsafe { System.alloc(layout) }
    }
    unsafe fn alloc_zeroed(&self, layout: Layout) -> *mut u8 {
        check();
        // SAFETY: as above.
        unsafe { System.alloc_zeroed(layout) }
    }
    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        check();
        // SAFETY: as above.
        unsafe { System.dealloc(ptr, layout) }
    }
    unsafe fn realloc(&self, ptr: *mut u8, layout: Layout, new_size: usize) -> *mut u8 {
        check();
        // SAFETY: as above.
        unsafe { System.realloc(ptr, layout, new_size) }
    }
}

/// Marks the current thread real-time until dropped; nests (the outer scope's state comes back).
pub struct RtScope {
    was: bool,
}

impl RtScope {
    pub fn enter() -> Self {
        let was = REAL_TIME.with(|f| f.replace(true));
        rtsan::enter();
        Self { was }
    }
}

impl Drop for RtScope {
    fn drop(&mut self) {
        rtsan::exit();
        let was = self.was;
        REAL_TIME.with(|f| f.set(was));
    }
}

/// Lifts the mark for a stretch the real-time contract allows to allocate (none on the audio path;
/// a test uses it to build something inside a callback it is driving by hand).
pub struct NonRtScope {
    was: bool,
}

impl NonRtScope {
    pub fn enter() -> Self {
        let was = REAL_TIME.with(|f| f.replace(false));
        rtsan::disable();
        Self { was }
    }
}

impl Drop for NonRtScope {
    fn drop(&mut self) {
        rtsan::enable();
        let was = self.was;
        REAL_TIME.with(|f| f.set(was));
    }
}

/// RealtimeSanitizer's region calls, or nothing without the feature.
#[cfg(all(feature = "rtsan", any(target_os = "macos", target_os = "linux")))]
mod rtsan {
    pub fn enter() {
        rtsan_standalone::realtime_enter();
    }
    pub fn exit() {
        rtsan_standalone::realtime_exit();
    }
    pub fn disable() {
        rtsan_standalone::disable();
    }
    pub fn enable() {
        rtsan_standalone::enable();
    }
}

#[cfg(not(all(feature = "rtsan", any(target_os = "macos", target_os = "linux"))))]
mod rtsan {
    pub fn enter() {}
    pub fn exit() {}
    pub fn disable() {}
    pub fn enable() {}
}
