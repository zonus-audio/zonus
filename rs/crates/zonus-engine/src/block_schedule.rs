//! Running a block's track tasks on several threads: the plan's
//! tasks as a `Dag` (a task waits for every source in its plan), on the worker pool's task board
//! (`task_board.rs`). A thread with no task to run helps the chains the running tasks have
//! published (`side_jobs.rs`, P-2) -- while it waits for the next task to be ready, and once the
//! tasks are all claimed, until the block's last task is done.

use crate::block_plan::BlockPlan;
use crate::dag::Dag;
use crate::perf::PerfShared;
use crate::task_board::Pusher;
use crate::worker_pool::WorkerPool;

#[derive(Debug, Default)]
pub(crate) struct BlockSchedule {
    dag: Dag,
    /// Per track, its node in the dag (its place among the plan's tasks).
    node_of: Vec<usize>,
}

impl BlockSchedule {
    /// Room for `ntracks`, so a block's `prepare` allocates nothing.
    pub(crate) fn with_capacity(ntracks: usize) -> Self {
        Self {
            dag: Dag::with_capacity(ntracks, 4 * ntracks),
            node_of: vec![0; ntracks],
        }
    }

    /// The dag of this block's plan: node `k` is the plan's `k`-th task. Allocates only when the
    /// tracks outgrew what the stage sized (a test changing them).
    pub(crate) fn prepare(&mut self, plan: &BlockPlan, ntracks: usize) {
        self.node_of.resize(ntracks, 0);
        for (k, &t) in plan.tasks().iter().enumerate() {
            self.node_of[t] = k;
        }
        let node_of = &self.node_of;
        self.dag.set_edges(plan.tasks().len(), || {
            plan.tasks()
                .iter()
                .enumerate()
                .flat_map(move |(k, &t)| plan.inputs_of(t).iter().map(move |c| (node_of[c.src], k)))
        });
    }

    /// Whether more than one task can run at once at the start of this block.
    pub(crate) fn has_width(&self) -> bool {
        self.dag.has_width()
    }

    /// Every task of `plan`, `run(track)` for each, on the calling thread and the pool's; returns
    /// once all have run, with their writes visible to the caller. `run` returns how long the task
    /// took when the block is measured; each thread's share of the block is then added to `perf`.
    /// The caller waits for the tasks, never for a thread (`task_board.rs`); a plan past the
    /// board's capacity runs here, in the serial order.
    pub(crate) fn run<F: Fn(usize) -> u64 + Sync>(
        &self,
        plan: &BlockPlan,
        pool: &WorkerPool,
        realtime: bool,
        perf: Option<&PerfShared>,
        run: &F,
    ) {
        self.dag.reset_counts();
        let tasks = plan.tasks();
        let node = |k: usize, push: &Pusher<'_>| {
            let took = run(tasks[k]);
            self.dag.release(k, |d| push.push(d));
            took
        };
        if pool.run_graph(self.dag.nodes(), self.dag.roots(), realtime, perf, &node) {
            return;
        }
        let cpu0 = perf.map_or(0, |_| crate::perf::thread_cpu_ns());
        let busy: u64 = tasks.iter().map(|&t| run(t)).sum();
        if let Some(p) = perf {
            p.note_thread(
                crate::worker_pool::thread_index(),
                busy,
                cpu0,
                tasks.len() as u64,
            );
        }
    }
}
