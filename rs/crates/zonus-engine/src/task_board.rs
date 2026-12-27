//! A block's tasks handed to the worker pool's threads with nothing owed to the caller:
//! the caller waits for its tasks to complete, never for a
//! thread. A thread that wakes late, or that the OS takes off its core while it holds no task,
//! holds the block up by nothing -- measured on Europe at 32 frames, such threads had stalled
//! blocks by up to 0.7 ms when the caller waited for every thread that had looked at the job.
//!
//! The board belongs to the pool and outlives every run on it. Each run has a generation, and
//! every word a thread can read outside a task carries it: the claim cursor (`head`), the run's
//! size (`count`), its completed tasks (`done`) and each queued task. A thread claims a task by a
//! compare-and-swap of `head` that names the generation, and only once the task is queued (ready):
//! no thread ever holds a place it cannot run yet. A claim of generation `g` succeeds only while
//! `g` has a task not yet done, so the caller of `g` is still waiting and everything the run points
//! at (the job on the caller's stack and what it reads) is alive. Between claim and completion the
//! thread may touch the run's data; after its completion it touches only the board. A late thread
//! that finds an older generation's words fails its claim and does nothing.

use std::sync::atomic::{AtomicBool, AtomicPtr, AtomicU64, AtomicUsize, Ordering};

use crate::dag::Backoff;
use crate::side_jobs::SideJobs;

/// The most tasks a run can have; a plan with more renders on the caller alone.
pub(crate) const CAPACITY: usize = 4096;

const LOW: u64 = 0xffff_ffff;

fn tag(generation: u64, value: u64) -> u64 {
    (generation << 32) | (value & LOW)
}

fn split(word: u64) -> (u64, u64) {
    (word >> 32, word & LOW)
}

/// A run's work as the threads see it: run task `k`, queue what it made ready through the
/// `Pusher`, return how long the task took (0 unmeasured).
struct GraphJob {
    run: unsafe fn(*const (), usize, &Pusher<'_>) -> u64,
    data: *const (),
}

/// Queues the tasks a completing task made ready, for the run it belongs to.
pub(crate) struct Pusher<'a> {
    run: &'a Run,
    generation: u64,
}

impl Pusher<'_> {
    pub(crate) fn push(&self, task: usize) {
        self.run.push(self.generation, task);
    }
}

pub(crate) enum Claim {
    Task(u64, usize),
    /// The run has tasks left, none ready yet.
    NotReady,
    /// Every task of the current run is claimed (or none is published).
    Exhausted,
}

/// One graph of tasks at a time, and the generation-tagged words that hand them out: the
/// mechanism both the block's tasks (`Board`) and a chain's parallel steps (`side_jobs.rs`) run on.
pub(crate) struct Run {
    /// The current run's generation; written by its caller alone.
    generation: AtomicU64,
    head: AtomicU64,
    count: AtomicU64,
    done: AtomicU64,
    /// The queue's next free place; only the caller and the run's claimants touch it.
    tail: AtomicUsize,
    queue: Box<[AtomicU64]>,
    job: AtomicPtr<GraphJob>,
}

impl Run {
    /// Room for runs of up to `capacity` tasks. Allocates: message thread.
    pub(crate) fn new(capacity: usize) -> Self {
        Self {
            generation: AtomicU64::new(0),
            head: AtomicU64::new(0),
            count: AtomicU64::new(0),
            done: AtomicU64::new(0),
            tail: AtomicUsize::new(0),
            queue: (0..capacity).map(|_| AtomicU64::new(0)).collect(),
            job: AtomicPtr::new(std::ptr::null_mut()),
        }
    }

    pub(crate) fn capacity(&self) -> usize {
        self.queue.len()
    }

    fn push(&self, generation: u64, task: usize) {
        let at = self.tail.fetch_add(1, Ordering::Relaxed);
        self.queue[at].store(tag(generation, task as u64), Ordering::Release);
    }

    /// The next ready task of the current run, if one is queued and nobody took it first.
    pub(crate) fn claim(&self) -> Claim {
        loop {
            let h = self.head.load(Ordering::Acquire);
            let (g, i) = split(h);
            let (cg, n) = split(self.count.load(Ordering::Acquire));
            if cg != g || i >= n {
                return Claim::Exhausted;
            }
            let (eg, task) = split(self.queue[i as usize].load(Ordering::Acquire));
            if eg != g {
                return Claim::NotReady;
            }
            if self
                .head
                .compare_exchange_weak(h, h + 1, Ordering::AcqRel, Ordering::Relaxed)
                .is_ok()
            {
                return Claim::Task(g, task as usize);
            }
        }
    }

    /// Runs the task claimed for `generation` and counts it done; what the task returned. After
    /// the count the run may be gone: nothing but `self` is touched.
    pub(crate) fn run_claimed(&self, generation: u64, task: usize) -> u64 {
        // SAFETY: the claim holds the run open -- its caller waits for this task -- so the job
        // published for it is the one in place, and alive.
        let job = unsafe { &*self.job.load(Ordering::Acquire) };
        let pusher = Pusher {
            run: self,
            generation,
        };
        // SAFETY: as above; `run` and `data` were made together.
        let took = unsafe { (job.run)(job.data, task, &pusher) };
        self.done.fetch_add(1, Ordering::AcqRel);
        took
    }

    /// Whether the current run still has tasks running or to run.
    pub(crate) fn running(&self) -> bool {
        let (cg, n) = split(self.count.load(Ordering::Acquire));
        let (dg, d) = split(self.done.load(Ordering::Acquire));
        cg == dg && d < n
    }

    /// Runs `n` tasks, `roots` the ones ready at the start, `run(k, push)` each, on the calling
    /// thread and whichever threads claim from this run; `wake()` once the run is published, and
    /// `task(g, k)` for each task the caller claims (it must call `run_claimed`), `idle()` while
    /// it has none. Returns once every task has completed, with their writes visible here; false,
    /// and nothing run, past the capacity. Caller: one thread at a time.
    pub(crate) fn run<F, W, T, I>(
        &self,
        n: usize,
        roots: impl Iterator<Item = usize>,
        run: &F,
        wake: W,
        mut task: T,
        mut idle: I,
    ) -> bool
    where
        F: Fn(usize, &Pusher<'_>) -> u64 + Sync,
        W: FnOnce(),
        T: FnMut(u64, usize),
        I: FnMut(),
    {
        if n > self.capacity() {
            return false;
        }
        unsafe fn call<F: Fn(usize, &Pusher<'_>) -> u64>(
            data: *const (),
            k: usize,
            push: &Pusher<'_>,
        ) -> u64 {
            // SAFETY: `data` is the `&F` `run` published, alive while a task of its run is held.
            unsafe { (*data.cast::<F>())(k, push) }
        }
        let job = GraphJob {
            run: call::<F>,
            data: (run as *const F).cast(),
        };
        let g = (self.generation.load(Ordering::Relaxed) + 1) & LOW;
        self.generation.store(g, Ordering::Relaxed);
        self.job
            .store((&job as *const GraphJob).cast_mut(), Ordering::SeqCst);
        self.count.store(tag(g, n as u64), Ordering::SeqCst);
        self.done.store(tag(g, 0), Ordering::SeqCst);
        self.tail.store(0, Ordering::Relaxed);
        for r in roots {
            self.push(g, r);
        }
        // Published: from here on a claim of this generation can succeed.
        self.head.store(tag(g, 0), Ordering::SeqCst);
        wake();
        let target = tag(g, n as u64);
        let mut wait = Backoff::default();
        while self.done.load(Ordering::Acquire) != target {
            match self.claim() {
                Claim::Task(g, k) => {
                    task(g, k);
                    wait = Backoff::default();
                }
                Claim::NotReady | Claim::Exhausted => {
                    idle();
                    wait.snooze();
                }
            }
        }
        true
    }
}

/// One pool thread's share of the runs since the caller last read it (0 is the caller's).
#[derive(Default)]
struct Tally {
    busy: AtomicU64,
    cpu: AtomicU64,
    ran: AtomicU64,
    steps: AtomicU64,
}

/// What a thread's share of a run came to, read by the caller once the run is done.
pub(crate) struct Share {
    pub busy: u64,
    pub cpu: u64,
    pub ran: u64,
    pub steps: u64,
}

/// The block's tasks on a worker pool: a [`Run`], the chains its tasks publish, and each thread's
/// share for the performance panel.
pub(crate) struct Board {
    run: Run,
    realtime: AtomicBool,
    measure: AtomicBool,
    /// The chains with parallel branches a running task publishes (`side_jobs.rs`).
    pub(crate) side: SideJobs,
    tallies: Box<[Tally]>,
}

impl Board {
    /// A board for the caller and `workers` threads. Allocates: message thread.
    pub(crate) fn new(workers: usize) -> Self {
        Self {
            run: Run::new(CAPACITY),
            realtime: AtomicBool::new(false),
            measure: AtomicBool::new(false),
            side: SideJobs::default(),
            tallies: (0..=workers).map(|_| Tally::default()).collect(),
        }
    }

    /// The claimed task, marked real-time and measured as the run asks. `slot`: this thread's
    /// tally.
    fn run_task(&self, generation: u64, task: usize, slot: usize) {
        let measure = self.measure.load(Ordering::Relaxed);
        let _rt = self
            .realtime
            .load(Ordering::Relaxed)
            .then(crate::rt_guard::RtScope::enter);
        let cpu0 = if measure {
            crate::perf::thread_cpu_ns()
        } else {
            0
        };
        let busy = self.run.run_claimed(generation, task);
        if measure && let Some(t) = self.tallies.get(slot) {
            t.busy.fetch_add(busy, Ordering::Relaxed);
            t.cpu.fetch_add(
                crate::perf::thread_cpu_ns().saturating_sub(cpu0),
                Ordering::Relaxed,
            );
            t.ran.fetch_add(1, Ordering::Relaxed);
        }
    }

    /// Steps of a running task's chain, while this thread has no task of its own.
    fn help(&self, slot: usize) {
        let _rt = self
            .realtime
            .load(Ordering::Relaxed)
            .then(crate::rt_guard::RtScope::enter);
        let (busy, steps) = self.side.help();
        if steps > 0
            && self.measure.load(Ordering::Relaxed)
            && let Some(t) = self.tallies.get(slot)
        {
            t.busy.fetch_add(busy, Ordering::Relaxed);
            t.steps.fetch_add(steps, Ordering::Relaxed);
        }
    }

    /// A worker's part: tasks of whichever run is current, and the chains they publish, until
    /// there is nothing left to claim or help with. Never waited for.
    pub(crate) fn work(&self, slot: usize) {
        let mut wait = Backoff::default();
        loop {
            match self.run.claim() {
                Claim::Task(g, task) => {
                    self.run_task(g, task, slot);
                    wait = Backoff::default();
                }
                Claim::NotReady => {
                    self.help(slot);
                    wait.snooze();
                }
                Claim::Exhausted => {
                    if !self.run.running() {
                        return;
                    }
                    self.help(slot);
                    wait.snooze();
                }
            }
        }
    }

    /// Runs `n` tasks, `roots` the ones ready at the start, `run(k, push)` each on the calling
    /// thread and whichever pool threads take part (`wake` is called once the run is published, to
    /// wake them); returns once every task has completed, with their writes visible here. False,
    /// and nothing run, when `n` is past [`CAPACITY`]. Caller: one thread at a time.
    pub(crate) fn run<F, W>(
        &self,
        n: usize,
        roots: impl Iterator<Item = usize>,
        realtime: bool,
        measure: bool,
        run: &F,
        wake: W,
    ) -> bool
    where
        F: Fn(usize, &Pusher<'_>) -> u64 + Sync,
        W: FnOnce(),
    {
        self.realtime.store(realtime, Ordering::Relaxed);
        self.measure.store(measure, Ordering::Relaxed);
        let _shared = crate::side_jobs::Entered::new(&self.side);
        self.run.run(
            n,
            roots,
            run,
            wake,
            |g, k| self.run_task(g, k, 0),
            || self.help(0),
        )
    }

    /// Thread `slot`'s share of the runs since the last read, back to nothing. The caller, after
    /// a run.
    pub(crate) fn take_share(&self, slot: usize) -> Option<Share> {
        let t = self.tallies.get(slot)?;
        Some(Share {
            busy: t.busy.swap(0, Ordering::Relaxed),
            cpu: t.cpu.swap(0, Ordering::Relaxed),
            ran: t.ran.swap(0, Ordering::Relaxed),
            steps: t.steps.swap(0, Ordering::Relaxed),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;

    /// A diamond and a chain: 0 -> {1, 2} -> 3, and 4 -> 5 -> 6.
    const EDGES: [(usize, usize); 6] = [(0, 1), (0, 2), (1, 3), (2, 3), (4, 5), (5, 6)];

    #[test]
    fn every_task_runs_once_after_its_sources_and_late_threads_cross_runs_harmlessly() {
        let board = Arc::new(Board::new(3));
        let stop = Arc::new(AtomicBool::new(false));
        // Three threads that work the board whenever they look, never woken: they arrive at
        // every point of a run and of the runs around it.
        let helpers: Vec<_> = (1..=3)
            .map(|slot| {
                let (board, stop) = (Arc::clone(&board), Arc::clone(&stop));
                std::thread::spawn(move || {
                    while !stop.load(Ordering::Relaxed) {
                        board.work(slot);
                        std::thread::yield_now();
                    }
                })
            })
            .collect();
        for round in 0..2000u64 {
            let order = std::sync::Mutex::new(Vec::new());
            let waiting: Vec<AtomicUsize> = (0..7)
                .map(|d| AtomicUsize::new(EDGES.iter().filter(|e| e.1 == d).count()))
                .collect();
            let run = |k: usize, push: &Pusher<'_>| {
                order.lock().unwrap().push((round, k));
                for &(s, d) in &EDGES {
                    if s == k && waiting[d].fetch_sub(1, Ordering::AcqRel) == 1 {
                        push.push(d);
                    }
                }
                1
            };
            assert!(board.run(7, [0, 4].into_iter(), false, false, &run, || {}));
            let order = order.into_inner().unwrap();
            assert_eq!(order.len(), 7, "round {round}: {order:?}");
            assert!(
                order.iter().all(|(r, _)| *r == round),
                "round {round}: {order:?}"
            );
            let at = |k: usize| order.iter().position(|(_, v)| *v == k).unwrap();
            for (s, d) in EDGES {
                assert!(at(s) < at(d), "round {round}: {s} before {d}: {order:?}");
            }
        }
        stop.store(true, Ordering::Relaxed);
        helpers.into_iter().for_each(|h| h.join().unwrap());
    }

    #[test]
    fn a_run_past_the_capacity_is_refused_and_runs_nothing() {
        let board = Board::new(0);
        let ran = AtomicUsize::new(0);
        let run = |_: usize, _: &Pusher<'_>| {
            ran.fetch_add(1, Ordering::Relaxed);
            0
        };
        assert!(!board.run(CAPACITY + 1, 0..1, false, false, &run, || {}));
        assert_eq!(ran.load(Ordering::Relaxed), 0);
    }
}
