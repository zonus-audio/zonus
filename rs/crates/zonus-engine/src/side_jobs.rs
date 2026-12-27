//! Work inside a task that other threads of the block may help with:
//! a track whose FX chain has parallel branches publishes the chain's steps as a `Dag`, and a
//! thread of the block with nothing of its own to do -- waiting for the next track to be ready, or
//! done with the tracks -- runs some of them. The publisher runs the steps too and never waits for
//! a helper to start: with nobody helping it runs every step itself, so nothing can deadlock.
//!
//! Each published chain runs on a slot's `task_board::Run`: a helper claims a step only once it is
//! ready, with a compare-and-swap that names the slot's generation, and touches the chain only
//! between that claim and the step's completion. The publisher waits for the steps, never for a
//! helper: one that looks at a slot late, or is taken off its core holding no step, holds the
//! chain up by nothing.

use std::cell::Cell;
use std::sync::atomic::{AtomicBool, Ordering};

use crate::dag::Dag;
use crate::task_board::{Claim, Pusher, Run};

/// How many jobs may be published at once (tracks in a block helping each other's chains).
const SLOTS: usize = 16;

/// The most steps a published chain can have; a bigger one runs on its publisher alone.
const STEPS: usize = 256;

struct Slot {
    /// Taken by the publisher whose chain the slot runs.
    owner: AtomicBool,
    run: Run,
}

impl Default for Slot {
    fn default() -> Self {
        Self {
            owner: AtomicBool::new(false),
            run: Run::new(STEPS),
        }
    }
}

/// The block's published jobs. Allocates when made: message thread.
#[derive(Default)]
pub(crate) struct SideJobs {
    slots: [Slot; SLOTS],
}

impl std::fmt::Debug for SideJobs {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("SideJobs")
    }
}

thread_local! {
    /// The block's jobs while this thread takes part in a block on several threads.
    static CURRENT: Cell<*const SideJobs> = const { Cell::new(std::ptr::null()) };
}

/// While alive, this thread's block shares jobs through `jobs`.
pub(crate) struct Entered(*const SideJobs);

impl Entered {
    pub(crate) fn new(jobs: &SideJobs) -> Self {
        Self(CURRENT.with(|c| c.replace(jobs)))
    }
}

impl Drop for Entered {
    fn drop(&mut self) {
        CURRENT.with(|c| c.set(self.0));
    }
}

/// Runs `dag`'s nodes, `run(k)` each, on this thread and on whichever threads of the block help;
/// returns once every node has completed, with their writes visible here. Outside a block shared
/// between threads, all of them run here, in node order as they become ready. The time of the
/// nodes this thread ran.
pub(crate) fn run_dag<F: Fn(usize) -> u64 + Sync>(dag: &Dag, run: &F) -> u64 {
    let jobs = CURRENT.with(Cell::get);
    if !jobs.is_null() {
        // SAFETY: `Entered` keeps the pointer to a `SideJobs` that outlives the block.
        if let Some(busy) = unsafe { &*jobs }.publish_and_run(dag, run) {
            return busy;
        }
    }
    dag.reset();
    dag.work(run, &|| {}).0
}

impl SideJobs {
    /// `dag` on a free slot, run here and by whoever helps; None when no slot is free or the dag
    /// has more steps than a slot holds (nothing ran: the caller runs it alone).
    fn publish_and_run<F: Fn(usize) -> u64 + Sync>(&self, dag: &Dag, run: &F) -> Option<u64> {
        if dag.nodes() > STEPS {
            return None;
        }
        let slot = self.slots.iter().find(|s| {
            s.owner
                .compare_exchange(false, true, Ordering::Acquire, Ordering::Relaxed)
                .is_ok()
        })?;
        dag.reset_counts();
        let step = |k: usize, push: &Pusher<'_>| {
            let took = run(k);
            dag.release(k, |d| push.push(d));
            took
        };
        let mut busy = 0;
        let ran = slot.run.run(
            dag.nodes(),
            dag.roots(),
            &step,
            || {},
            |g, k| busy += slot.run.run_claimed(g, k),
            || {},
        );
        debug_assert!(ran, "the step count was checked against the slot's room");
        slot.owner.store(false, Ordering::Release);
        Some(busy)
    }

    /// Help whatever is published, until there is nothing ready to claim; the time it ran steps,
    /// and how many.
    pub(crate) fn help(&self) -> (u64, u64) {
        let (mut busy, mut ran) = (0, 0);
        for s in &self.slots {
            if !s.owner.load(Ordering::Relaxed) {
                continue;
            }
            while let Claim::Task(g, k) = s.run.claim() {
                busy += s.run.run_claimed(g, k);
                ran += 1;
            }
        }
        (busy, ran)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;

    #[test]
    fn helpers_run_published_steps_once_after_their_sources_and_late_ones_do_nothing() {
        // A diamond and a chain: 0 -> {1, 2} -> 3, and 4 -> 5 -> 6.
        let edges = [(0, 1), (0, 2), (1, 3), (2, 3), (4, 5), (5, 6)];
        let mut dag = Dag::with_capacity(7, edges.len());
        dag.set_edges(7, || edges.iter().copied());
        let jobs = Arc::new(SideJobs::default());
        let stop = Arc::new(AtomicBool::new(false));
        let helped = Arc::new(std::sync::atomic::AtomicU64::new(0));
        // Helpers that look at the slots all the time: before, during and after each chain.
        let helpers: Vec<_> = (0..3)
            .map(|_| {
                let (jobs, stop, helped) =
                    (Arc::clone(&jobs), Arc::clone(&stop), Arc::clone(&helped));
                std::thread::spawn(move || {
                    while !stop.load(Ordering::Relaxed) {
                        helped.fetch_add(jobs.help().1, Ordering::Relaxed);
                        std::thread::yield_now();
                    }
                })
            })
            .collect();
        let _in = Entered::new(&jobs);
        for round in 0..2000 {
            let order = std::sync::Mutex::new(Vec::new());
            let run = |k: usize| {
                order.lock().unwrap().push((round, k));
                0
            };
            run_dag(&dag, &run);
            let order = order.into_inner().unwrap();
            assert_eq!(order.len(), 7, "round {round}: {order:?}");
            assert!(
                order.iter().all(|(r, _)| *r == round),
                "round {round}: {order:?}"
            );
            let at = |k: usize| order.iter().position(|(_, v)| *v == k).unwrap();
            for (s, d) in edges {
                assert!(at(s) < at(d), "round {round}: {s} before {d}: {order:?}");
            }
        }
        stop.store(true, Ordering::Relaxed);
        helpers.into_iter().for_each(|h| h.join().unwrap());
        println!("helpers ran {} steps", helped.load(Ordering::Relaxed));
    }

    #[test]
    fn a_chain_past_a_slots_room_runs_on_its_publisher() {
        let edges: Vec<(usize, usize)> = (0..STEPS).map(|k| (k, k + 1)).collect();
        let mut dag = Dag::with_capacity(STEPS + 1, edges.len());
        dag.set_edges(STEPS + 1, || edges.iter().copied());
        let jobs = SideJobs::default();
        let _in = Entered::new(&jobs);
        let ran = std::sync::atomic::AtomicUsize::new(0);
        run_dag(&dag, &|_| {
            ran.fetch_add(1, Ordering::Relaxed);
            0
        });
        assert_eq!(ran.load(Ordering::Relaxed), STEPS + 1);
    }
}
