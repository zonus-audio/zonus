//! The engine's worker threads: started once, parked between
//! blocks, and woken for one. Two ways to hand them work:
//!
//! - [`WorkerPool::run_graph`], the block's tasks: through the pool's `TaskBoard`
//!   (`task_board.rs`), where the caller waits for its tasks and never for a thread.
//! - [`WorkerPool::broadcast`], the render-ahead side's rounds: the same job on every thread
//!   that wakes in time, the caller waiting for each one that looked at it.
//!
//! Nothing here allocates or locks once the pool exists. A job is published through an atomic
//! pointer and an epoch; a worker counts itself in (`in_job`) before it reads the pointer, and the
//! caller clears the pointer and then waits for the count to reach zero before it returns -- both
//! sides sequentially consistent, so a worker either runs the job while the caller still waits, or
//! sees no job. Waking is `Thread::unpark`, which takes no lock and does not allocate (a futex on
//! Linux, a dispatch semaphore on macOS), done as a tree: the caller wakes two workers and each
//! woken worker two more (`wake_children`), so the caller pays two wakes a block whatever the
//! pool's size -- eleven of them, one after another, had cost the callback about 30 us of a 667 us
//! block. A token left by an `unpark` that came first makes the
//! next `park` return at once, so no wake is lost.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicPtr, AtomicU64, AtomicUsize, Ordering};
use std::thread::{JoinHandle, Thread};

/// What a worker does when it starts, before its first job, given its index (1..) -- join the
/// device's real-time context (`EngineHandle::realtime_setup`) -- and what it holds until it ends,
/// dropped on the same thread (a macOS workgroup is left by the thread that joined it).
pub type WorkerSetup = Arc<dyn Fn(usize) -> Box<dyn std::any::Any> + Send + Sync>;

thread_local! {
    /// Which of a pool's threads this is: 0 the caller's (the device's), 1.. its workers.
    static INDEX: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

/// The calling thread's index in its pool (0 for any thread that is not a worker).
pub(crate) fn thread_index() -> usize {
    INDEX.with(std::cell::Cell::get)
}

/// The calling thread's index from now on: a thread that leads a pool of its own (the
/// render-ahead side's, `ahead_runner.rs`).
pub(crate) fn set_thread_index(index: usize) {
    INDEX.with(|i| i.set(index));
}

/// A job as the workers see it: a function and the data it reads, erased.
struct Job {
    run: unsafe fn(*const ()),
    data: *const (),
    realtime: bool,
}

struct Shared {
    board: crate::task_board::Board,
    /// The workers, in slot order (slot `k` is `threads[k - 1]`); set once they are spawned.
    threads: std::sync::OnceLock<Vec<Thread>>,
    epoch: AtomicU64,
    job: AtomicPtr<Job>,
    in_job: AtomicUsize,
    shutdown: AtomicBool,
}

pub struct WorkerPool {
    shared: Arc<Shared>,
    threads: Vec<Thread>,
    handles: Vec<JoinHandle<()>>,
}

impl std::fmt::Debug for WorkerPool {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "WorkerPool({} workers)", self.threads.len())
    }
}

impl WorkerPool {
    /// `workers` threads beside the caller's. Allocates and spawns: message thread.
    pub fn new(workers: usize, setup: Option<WorkerSetup>) -> Self {
        Self::with_base(workers, setup, 0, "Zonus audio worker")
    }

    /// The same, the workers indexed from `base + 1` and named `name` and their number: a pool
    /// beside the callback's (the render-ahead side's), its threads apart in the figures.
    pub(crate) fn with_base(
        workers: usize,
        setup: Option<WorkerSetup>,
        base: usize,
        name: &str,
    ) -> Self {
        let shared = Arc::new(Shared {
            board: crate::task_board::Board::new(workers),
            threads: std::sync::OnceLock::new(),
            epoch: AtomicU64::new(0),
            job: AtomicPtr::new(std::ptr::null_mut()),
            in_job: AtomicUsize::new(0),
            shutdown: AtomicBool::new(false),
        });
        let handles: Vec<JoinHandle<()>> = (0..workers)
            .map(|k| {
                let shared = Arc::clone(&shared);
                let setup = setup.clone();
                std::thread::Builder::new()
                    .name(format!("{name} {}", k + 1))
                    .spawn(move || {
                        INDEX.with(|i| i.set(base + k + 1));
                        let held = setup.map(|s| s(base + k + 1));
                        worker(&shared, k + 1);
                        drop(held);
                    })
                    .expect("a worker thread")
            })
            .collect();
        let threads: Vec<Thread> = handles.iter().map(|h| h.thread().clone()).collect();
        let _ = shared.threads.set(threads.clone());
        Self {
            shared,
            threads,
            handles,
        }
    }

    /// A pool for `threads` threads in all (the caller's one of them); none for one.
    pub fn for_threads(threads: usize, setup: Option<WorkerSetup>) -> Option<Box<Self>> {
        let workers = threads.max(1) - 1;
        (workers > 0).then(|| Box::new(Self::new(workers, setup)))
    }

    pub fn workers(&self) -> usize {
        self.threads.len()
    }

    /// `n` tasks, `roots` the ones ready at the start, `run(k, push)` each -- `push` queues a
    /// task the completed one made ready -- on the calling thread and on whichever workers take
    /// part; returns once every task has completed, with their writes visible to the caller. It
    /// waits for tasks only: a worker that wakes late, or is taken off its core holding no task,
    /// holds nothing up. `realtime`: the tasks run marked real-time (`RtScope`). `perf`: each
    /// thread's share is added to it as one block. False, and nothing run, past
    /// `task_board::CAPACITY` tasks.
    pub(crate) fn run_graph<F>(
        &self,
        n: usize,
        roots: impl Iterator<Item = usize>,
        realtime: bool,
        perf: Option<&crate::perf::PerfShared>,
        run: &F,
    ) -> bool
    where
        F: Fn(usize, &crate::task_board::Pusher<'_>) -> u64 + Sync,
    {
        let s = &*self.shared;
        let ran = s.board.run(n, roots, realtime, perf.is_some(), run, || {
            s.epoch.fetch_add(1, Ordering::SeqCst);
            wake_children(s, 0);
        });
        if ran && let Some(p) = perf {
            let base = thread_index();
            for slot in 0..=self.threads.len() {
                if let Some(share) = s.board.take_share(slot) {
                    p.note_share(base + slot, share.busy, share.cpu, share.ran, share.steps);
                }
            }
        }
        ran
    }

    /// Runs `f` on the calling thread and on every worker that wakes in time, and returns once
    /// every call has returned. `realtime`: the workers mark themselves real-time for the call
    /// (`RtScope`), as the live callback's thread is.
    pub fn broadcast<F: Fn() + Sync>(&self, realtime: bool, f: &F) {
        unsafe fn call<F: Fn()>(data: *const ()) {
            // SAFETY: `data` is the `&F` `broadcast` published, alive until it returns.
            unsafe { (*data.cast::<F>())() }
        }
        let job = Job {
            run: call::<F>,
            data: (f as *const F).cast(),
            realtime,
        };
        let s = &*self.shared;
        s.job
            .store((&job as *const Job).cast_mut(), Ordering::SeqCst);
        s.epoch.fetch_add(1, Ordering::SeqCst);
        wake_children(s, 0);
        f();
        s.job.store(std::ptr::null_mut(), Ordering::SeqCst);
        while s.in_job.load(Ordering::SeqCst) != 0 {
            std::hint::spin_loop();
        }
    }
}

/// Wakes the two slots below `slot` in the wake tree (`2 slot + 1` and `2 slot + 2`; 0 is the
/// caller's). No lock, no allocation.
fn wake_children(s: &Shared, slot: usize) {
    let Some(threads) = s.threads.get() else {
        return;
    };
    for child in [2 * slot + 1, 2 * slot + 2] {
        if let Some(t) = threads.get(child - 1) {
            t.unpark();
        }
    }
}

fn worker(s: &Shared, slot: usize) {
    let _shared = crate::side_jobs::Entered::new(&s.board.side);
    let mut seen = 0;
    loop {
        if s.shutdown.load(Ordering::Acquire) {
            return;
        }
        let epoch = s.epoch.load(Ordering::SeqCst);
        if epoch == seen {
            std::thread::park();
            continue;
        }
        seen = epoch;
        wake_children(s, slot);
        s.in_job.fetch_add(1, Ordering::SeqCst);
        let job = s.job.load(Ordering::SeqCst);
        if !job.is_null() {
            // SAFETY: the job stays alive while `in_job` counts this thread (`broadcast` waits).
            let job = unsafe { &*job };
            let _rt = job.realtime.then(crate::rt_guard::RtScope::enter);
            // SAFETY: as above; `run` and `data` were made together.
            unsafe { (job.run)(job.data) };
        }
        s.in_job.fetch_sub(1, Ordering::SeqCst);
        // The block's tasks, if a run is on: nothing here is waited for.
        s.board.work(slot);
    }
}

impl Drop for WorkerPool {
    fn drop(&mut self) {
        self.shared.shutdown.store(true, Ordering::Release);
        for t in &self.threads {
            t.unpark();
        }
        for h in self.handles.drain(..) {
            let _ = h.join();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_thread_runs_the_job_and_the_caller_waits_for_them() {
        let pool = WorkerPool::new(3, None);
        for round in 1..=200usize {
            let hits = AtomicUsize::new(0);
            let claimed = AtomicUsize::new(0);
            pool.broadcast(false, &|| {
                // Share 64 items among whoever runs: each is taken exactly once.
                while claimed.fetch_add(1, Ordering::Relaxed) < 64 {
                    hits.fetch_add(1, Ordering::Relaxed);
                }
            });
            assert_eq!(hits.load(Ordering::Relaxed), 64, "round {round}");
        }
    }

    #[test]
    fn the_wake_tree_reaches_every_worker() {
        let pool = WorkerPool::new(7, None);
        let seen: Vec<AtomicUsize> = (0..8).map(|_| AtomicUsize::new(0)).collect();
        let run = |_: usize, _: &crate::task_board::Pusher<'_>| {
            seen[thread_index()].fetch_add(1, Ordering::Relaxed);
            // Long enough that a worker woken at the tree's bottom still finds tasks.
            std::thread::sleep(std::time::Duration::from_micros(200));
            0
        };
        for _ in 0..50 {
            assert!(pool.run_graph(64, 0..64, false, None, &run));
        }
        let counts: Vec<usize> = seen.iter().map(|c| c.load(Ordering::Relaxed)).collect();
        assert_eq!(counts.iter().sum::<usize>(), 50 * 64, "{counts:?}");
        assert!(
            counts.iter().all(|&c| c > 0),
            "every thread ran tasks: {counts:?}"
        );
    }
}
