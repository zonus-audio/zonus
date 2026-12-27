//! Running a graph of jobs on whichever threads take part:
//! a job is handed out once every job it depends on has completed. Each keeps a count of what it
//! still waits for; a completing job decrements its dependents' counts (acquire-release, so the
//! last to finish sees every source's writes) and pushes one whose count reached zero onto a
//! queue. The queue is a fixed array: every job is pushed exactly once per run, and a thread
//! claims the next place only once a job is in it -- a thread that claimed an empty place and was
//! then taken off its core would hold up whatever waits for the job that lands there.
//!
//! Two users: a block's track tasks (`block_schedule.rs`, edges rebuilt each block, run through
//! the pool's task board with `reset_counts`, `roots` and `release`) and an FX chain's steps
//! (`fx_graph.rs`, edges fixed when the chain is laid out, run with `work`). Nodes are dense,
//! `0..n`.

use std::sync::atomic::{AtomicUsize, Ordering};

/// A wait on another thread's progress: a few spins, then the core is given back each time
/// (`yield_now` takes no lock and allocates nothing), so a thread with nothing to do does not keep
/// a core from the one doing the work -- on a machine with more threads than cores the spinning
/// had made a block of four threads slower than one.
#[derive(Default)]
pub(crate) struct Backoff(u32);

impl Backoff {
    const SPINS: u32 = 64;

    pub(crate) fn snooze(&mut self) {
        if self.0 < Self::SPINS {
            self.0 += 1;
            std::hint::spin_loop();
        } else {
            std::thread::yield_now();
        }
    }
}

#[derive(Debug, Default)]
pub(crate) struct Dag {
    nodes: usize,
    /// Per node, what it waits for in all (the edges'), and what it still waits for this run.
    counts: Vec<usize>,
    waiting: Vec<AtomicUsize>,
    /// The ready nodes in the order they became ready, as node + 1 (0: not yet filled).
    queue: Vec<AtomicUsize>,
    head: AtomicUsize,
    tail: AtomicUsize,
    /// Node `s`'s dependents are `dependents[dep_start[s]..dep_start[s + 1]]`, one per edge.
    dep_start: Vec<usize>,
    dependents: Vec<usize>,
    /// How many nodes have no source.
    roots: usize,
    /// Nodes completed this run.
    done: AtomicUsize,
}

impl Dag {
    /// Room for `nodes` and `edges`, so `set_edges` allocates nothing.
    pub(crate) fn with_capacity(nodes: usize, edges: usize) -> Self {
        Self {
            counts: Vec::with_capacity(nodes),
            waiting: (0..nodes).map(|_| AtomicUsize::new(0)).collect(),
            queue: (0..nodes).map(|_| AtomicUsize::new(0)).collect(),
            dep_start: Vec::with_capacity(nodes + 1),
            dependents: Vec::with_capacity(edges),
            ..Self::default()
        }
    }

    /// Whether more than one node can run at once at the start.
    pub(crate) fn has_width(&self) -> bool {
        self.roots >= 2
    }

    /// Whether two nodes can ever run at once: several roots, or a node two others wait for.
    pub(crate) fn has_branches(&self) -> bool {
        self.has_width() || self.dep_start.windows(2).any(|w| w[1] - w[0] >= 2)
    }

    /// `nodes` nodes and the edges `(source, dependent)` that `edges()` gives (asked twice: once
    /// to count, once to place). Allocates only past what `with_capacity` made room for.
    pub(crate) fn set_edges<I: Iterator<Item = (usize, usize)>>(
        &mut self,
        nodes: usize,
        edges: impl Fn() -> I,
    ) {
        self.nodes = nodes;
        if self.waiting.len() < nodes {
            self.waiting.resize_with(nodes, AtomicUsize::default);
            self.queue.resize_with(nodes, AtomicUsize::default);
        }
        self.counts.clear();
        self.counts.resize(nodes, 0);
        self.dep_start.clear();
        self.dep_start.resize(nodes + 1, 0);
        for (s, d) in edges() {
            self.dep_start[s + 1] += 1;
            self.counts[d] += 1;
        }
        for s in 0..nodes {
            self.dep_start[s + 1] += self.dep_start[s];
        }
        self.dependents.clear();
        self.dependents.resize(self.dep_start[nodes], 0);
        // `waiting` serves as the placing cursor; `reset` gives it its real value.
        for s in 0..nodes {
            self.waiting[s].store(self.dep_start[s], Ordering::Relaxed);
        }
        for (s, d) in edges() {
            let at = self.waiting[s].fetch_add(1, Ordering::Relaxed);
            self.dependents[at] = d;
        }
        self.roots = self.counts.iter().filter(|c| **c == 0).count();
    }

    /// How many nodes this run has.
    pub(crate) fn nodes(&self) -> usize {
        self.nodes
    }

    /// Every count back, for a run that queues its ready nodes elsewhere (`task_board.rs`).
    pub(crate) fn reset_counts(&self) {
        for k in 0..self.nodes {
            self.waiting[k].store(self.counts[k], Ordering::Relaxed);
        }
    }

    /// The nodes with no source, in node order.
    pub(crate) fn roots(&self) -> impl Iterator<Item = usize> + '_ {
        (0..self.nodes).filter(|&k| self.counts[k] == 0)
    }

    /// `node` has completed: `ready(d)` for each dependent it was the last source of.
    pub(crate) fn release(&self, node: usize, mut ready: impl FnMut(usize)) {
        for &d in &self.dependents[self.dep_start[node]..self.dep_start[node + 1]] {
            if self.waiting[d].fetch_sub(1, Ordering::AcqRel) == 1 {
                ready(d);
            }
        }
    }

    /// Ready for a run: every count back, the roots queued in node order. Before any thread runs.
    pub(crate) fn reset(&self) {
        for q in &self.queue[..self.nodes] {
            q.store(0, Ordering::Relaxed);
        }
        self.head.store(0, Ordering::Relaxed);
        self.tail.store(0, Ordering::Relaxed);
        self.done.store(0, Ordering::Relaxed);
        for k in 0..self.nodes {
            self.waiting[k].store(self.counts[k], Ordering::Relaxed);
            if self.counts[k] == 0 {
                self.push(k);
            }
        }
    }

    fn push(&self, k: usize) {
        let at = self.tail.fetch_add(1, Ordering::Relaxed);
        self.queue[at].store(k + 1, Ordering::Release);
    }

    /// Whether every node of this run has completed (with their writes visible to the caller).
    #[cfg(test)]
    pub(crate) fn finished(&self) -> bool {
        self.done.load(Ordering::Acquire) >= self.nodes
    }

    /// Nodes until there are none left to claim: `run(k)` for each, and while a claimed slot is
    /// not filled yet, `meanwhile()` (other work the thread can help with). The time the nodes
    /// took (the sum of what `run` returns) and how many ran.
    pub(crate) fn work<F: Fn(usize) -> u64, M: Fn()>(&self, run: &F, meanwhile: &M) -> (u64, u64) {
        let (mut busy, mut ran) = (0, 0);
        let mut wait = Backoff::default();
        loop {
            let k = self.head.load(Ordering::Relaxed);
            if k >= self.nodes {
                return (busy, ran);
            }
            let v = self.queue[k].load(Ordering::Acquire);
            if v == 0 {
                // Not ready yet: nothing claimed, so nothing waits on this thread.
                meanwhile();
                wait.snooze();
                continue;
            }
            if self
                .head
                .compare_exchange_weak(k, k + 1, Ordering::Relaxed, Ordering::Relaxed)
                .is_err()
            {
                continue;
            }
            wait = Backoff::default();
            let node = v - 1;
            busy += run(node);
            ran += 1;
            self.release(node, |d| self.push(d));
            self.done.fetch_add(1, Ordering::AcqRel);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Mutex;

    #[test]
    fn every_node_runs_once_after_its_sources_on_several_threads() {
        // A diamond and a chain: 0 -> {1, 2} -> 3, and 4 -> 5 -> 6.
        let edges = [(0, 1), (0, 2), (1, 3), (2, 3), (4, 5), (5, 6)];
        let mut dag = Dag::with_capacity(7, edges.len());
        dag.set_edges(7, || edges.iter().copied());
        assert!(dag.has_width(), "0 and 4 start together");
        for _ in 0..200 {
            dag.reset();
            let order = Mutex::new(Vec::new());
            let run = |k: usize| {
                order.lock().unwrap().push(k);
                1
            };
            std::thread::scope(|s| {
                for _ in 0..3 {
                    s.spawn(|| dag.work(&run, &|| {}));
                }
            });
            assert!(dag.finished());
            let order = order.into_inner().unwrap();
            let at = |k: usize| order.iter().position(|v| *v == k).unwrap();
            assert_eq!(order.len(), 7, "{order:?}");
            for (s, d) in edges {
                assert!(at(s) < at(d), "{s} before {d}: {order:?}");
            }
        }
    }
}
