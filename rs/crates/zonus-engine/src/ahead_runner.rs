//! The render-ahead side: a thread of its own with a
//! worker pool of its own that keeps every slot's ring filled, a lookahead's worth of blocks past
//! the callback's, while the transport plays. Made on the message thread, handed to the callback
//! (`Command::Anticipation`), and joined back on the message thread.
//!
//! A round gives each slot that needs one a block, on the pool's threads -- the empty rings first,
//! since the callback may be waiting for them -- and the threads with no slot left help the chains
//! still running (P-2's side jobs). Between rounds the thread leaves the stage, so the callback
//! replacing it waits one round at most; with nothing to render it parks until the callback wakes
//! it (every block), or 2 ms.

use std::sync::atomic::{AtomicBool, AtomicI64, AtomicPtr, AtomicUsize, Ordering};
use std::sync::{Arc, OnceLock};
use std::thread::{JoinHandle, Thread};
use std::time::Duration;

use crate::anticipation::{AheadStage, Slot};
use crate::dag::Backoff;
use crate::engine_render::plugin_transport_at;
use crate::live::LiveShared;
use crate::perf::AHEAD_THREAD_BASE;
use crate::side_jobs::{Entered, SideJobs};
use crate::track_task::{ChainBlock, copy_channels, render_chain};
use crate::transport::Transport;
use crate::types::SampleCount;
use crate::worker_pool::{WorkerPool, WorkerSetup};

/// What the callback and the render-ahead side share.
#[derive(Debug, Default)]
pub struct AheadShared {
    /// The stage that plays, published by the callback; null for none.
    current: AtomicPtr<AheadStage>,
    /// The stage the render-ahead side is inside, null between rounds.
    using: AtomicPtr<AheadStage>,
    /// The callback's block: where a slot starts again when its epoch moved.
    head_pos: AtomicI64,
    head_n: AtomicUsize,
    stop: AtomicBool,
    thread: OnceLock<Thread>,
}

impl AheadShared {
    /// Where the callback's block is, before its tasks run.
    pub(crate) fn publish_head(&self, pos: SampleCount, n: usize) {
        self.head_pos.store(pos, Ordering::Release);
        self.head_n.store(n, Ordering::Release);
    }

    /// The callback's block. Read apart from each other, the two can be a block apart; a slot that
    /// starts from a wrong one is told so by the next pull and starts again.
    pub(crate) fn head(&self) -> (SampleCount, usize) {
        (
            self.head_pos.load(Ordering::Acquire),
            self.head_n.load(Ordering::Acquire),
        )
    }

    /// Wake the render-ahead thread (no lock, no allocation: `Thread::unpark`).
    pub(crate) fn wake(&self) {
        if let Some(t) = self.thread.get() {
            t.unpark();
        }
    }

    /// The stage that plays from now on; returns once the render-ahead side is out of the one
    /// before. Callback.
    pub(crate) fn replace_stage(&self, stage: Option<&AheadStage>) {
        let new = stage.map_or(std::ptr::null_mut(), |s| {
            (s as *const AheadStage).cast_mut()
        });
        let old = self.current.swap(new, Ordering::SeqCst);
        if old.is_null() || old == new {
            return;
        }
        self.wake();
        let mut wait = Backoff::default();
        while self.using.load(Ordering::SeqCst) == old {
            wait.snooze();
        }
    }

    /// Inside the stage that plays, for a round (the Dekker pattern: `replace_stage` sees this
    /// thread inside, or this thread sees the new stage).
    fn enter(&self) -> *const AheadStage {
        loop {
            let p = self.current.load(Ordering::SeqCst);
            self.using.store(p, Ordering::SeqCst);
            if self.current.load(Ordering::SeqCst) == p {
                return p;
            }
        }
    }

    fn leave(&self) {
        self.using.store(std::ptr::null_mut(), Ordering::SeqCst);
    }
}

/// The render-ahead thread; dropping it stops and joins it (message thread).
pub struct AheadRunner {
    shared: Arc<AheadShared>,
    handle: Option<JoinHandle<()>>,
}

impl std::fmt::Debug for AheadRunner {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("AheadRunner")
    }
}

/// What a round reads: the transport the blocks are rendered against, and the figures.
struct RoundCtx {
    transport: Arc<Transport>,
    live: Arc<LiveShared>,
    side: SideJobs,
}

impl AheadRunner {
    /// A render-ahead side on `threads` threads (its own and `threads - 1` workers), each running
    /// `setup` first (the device's real-time context). Spawns: message thread.
    pub fn start(
        threads: usize,
        setup: Option<WorkerSetup>,
        transport: Arc<Transport>,
        live: Arc<LiveShared>,
    ) -> Box<Self> {
        let shared = Arc::new(AheadShared::default());
        // arc-swap's first load on a thread allocates its debt slot: made as each thread starts,
        // before any round, rather than in one.
        let warmed: WorkerSetup = {
            let (transport, setup) = (Arc::clone(&transport), setup);
            Arc::new(move |index| {
                drop(transport.tempo_map());
                drop(transport.meter_map());
                match setup.as_ref() {
                    Some(s) => s(index),
                    None => Box::new(()),
                }
            })
        };
        let pool = (threads > 1).then(|| {
            WorkerPool::with_base(
                threads - 1,
                Some(Arc::clone(&warmed)),
                AHEAD_THREAD_BASE,
                "Zonus render-ahead worker",
            )
        });
        let ctx = RoundCtx {
            transport,
            live,
            side: SideJobs::default(),
        };
        let s = Arc::clone(&shared);
        let handle = std::thread::Builder::new()
            .name("Zonus render-ahead".into())
            .spawn(move || run(&s, pool, &ctx, &warmed))
            .expect("the render-ahead thread");
        let _ = shared.thread.set(handle.thread().clone());
        Box::new(Self {
            shared,
            handle: Some(handle),
        })
    }

    pub(crate) fn shared(&self) -> &AheadShared {
        &self.shared
    }
}

impl Drop for AheadRunner {
    fn drop(&mut self) {
        self.shared.stop.store(true, Ordering::Release);
        self.shared.wake();
        if let Some(h) = self.handle.take() {
            let _ = h.join();
        }
    }
}

fn run(shared: &AheadShared, pool: Option<WorkerPool>, ctx: &RoundCtx, setup: &WorkerSetup) {
    crate::worker_pool::set_thread_index(AHEAD_THREAD_BASE);
    let held = setup(AHEAD_THREAD_BASE);
    while !shared.stop.load(Ordering::Acquire) {
        let stage = shared.enter();
        // SAFETY: the callback does not let a stage go while this thread is inside it (`enter`).
        let worked = unsafe { stage.as_ref() }.is_some_and(|stage| {
            let _rt = crate::rt_guard::RtScope::enter();
            round(stage, shared, pool.as_ref(), ctx)
        });
        shared.leave();
        if !worked {
            std::thread::park_timeout(Duration::from_millis(2));
        }
    }
    drop(pool);
    drop(held);
}

/// One block for each slot that needs one; whether any was rendered.
fn round(
    stage: &AheadStage,
    shared: &AheadShared,
    pool: Option<&WorkerPool>,
    ctx: &RoundCtx,
) -> bool {
    let (_, head_n) = shared.head();
    if head_n == 0 {
        return false;
    }
    // The block the callback reads next, and the lookahead's after it.
    let target = (stage.lookahead as usize).div_ceil(head_n) + 1;
    // SAFETY: `order` is this thread's alone; the pool's threads only read it during the round.
    let order = unsafe { &mut *stage.order.get() };
    order.clear();
    let wants = |s: &Slot| s.is_ahead() && s.fill() < target.min(s.capacity());
    order.extend(
        (0..stage.slots.len()).filter(|&k| wants(&stage.slots[k]) && stage.slots[k].fill() == 0),
    );
    order.extend(
        (0..stage.slots.len()).filter(|&k| wants(&stage.slots[k]) && stage.slots[k].fill() > 0),
    );
    if order.is_empty() {
        return false;
    }
    let order: &[usize] = order;
    let measure = ctx.live.perf().enabled();
    let (next, done, did) = (
        AtomicUsize::new(0),
        AtomicUsize::new(0),
        AtomicBool::new(false),
    );
    let job = || {
        let _shared = Entered::new(&ctx.side);
        let cpu0 = if measure {
            crate::perf::thread_cpu_ns()
        } else {
            0
        };
        let (mut busy, mut ran) = (0, 0);
        loop {
            let j = next.fetch_add(1, Ordering::Relaxed);
            if j >= order.len() {
                break;
            }
            if let Some(took) = render_one(&stage.slots[order[j]], target, shared, ctx, measure) {
                did.store(true, Ordering::Relaxed);
                busy += took;
                ran += 1;
            }
            done.fetch_add(1, Ordering::AcqRel);
        }
        // Out of slots: the chains still running may have steps to share.
        let mut wait = Backoff::default();
        while done.load(Ordering::Acquire) < order.len() {
            let (b, _) = ctx.side.help();
            busy += b;
            wait.snooze();
        }
        if measure {
            ctx.live
                .perf()
                .note_thread(crate::worker_pool::thread_index(), busy, cpu0, ran);
        }
    };
    match pool {
        Some(p) => p.broadcast(true, &job),
        None => job(),
    }
    did.load(Ordering::Relaxed)
}

/// Slot `slot`'s next block, when it is still ahead and its ring has room below `target`; how
/// long it took (0 unmeasured), or None when nothing was rendered.
fn render_one(
    slot: &Slot,
    target: usize,
    shared: &AheadShared,
    ctx: &RoundCtx,
    measure: bool,
) -> Option<u64> {
    slot.busy.store(true, Ordering::SeqCst);
    let took = if slot.is_ahead_for_render() {
        // SAFETY: AHEAD and busy: the slot's track and cursor are this thread's (anticipation.rs).
        unsafe { render_block(slot, target, shared, ctx, measure) }
    } else {
        None
    };
    slot.busy.store(false, Ordering::Release);
    took
}

/// # Safety
/// The caller holds the slot: AHEAD, and `busy` set by this thread.
unsafe fn render_block(
    slot: &Slot,
    target: usize,
    shared: &AheadShared,
    ctx: &RoundCtx,
    measure: bool,
) -> Option<u64> {
    // SAFETY: the caller's contract.
    let (t, cur) = unsafe { (&mut *slot.other.get(), &mut *slot.cursor.get()) };
    let epoch = slot.epoch.load(Ordering::Acquire);
    if cur.epoch != epoch {
        cur.epoch = epoch;
        cur.next = shared.head();
    }
    let (pos, n) = cur.next;
    if n == 0 || n > cur.buf.num_samples() || slot.fill() >= target.min(slot.capacity()) {
        return None;
    }
    let started = measure.then(std::time::Instant::now);
    let transport = &*ctx.transport;
    let tempo_generation = transport.tempo_map_generation();
    let tempo_map = transport.tempo_map();
    // The serial engine's edges, as this track sees its own blocks: a jump (a loop's wrap, a
    // locate) releases and chases, a start chases.
    let start_edge = !cur.was_playing;
    let jumped = !start_edge && pos != cur.next_expected;
    let chase = start_edge || jumped;
    cur.was_playing = true;
    cur.next_expected = pos + n as SampleCount;
    if chase {
        t.reset_cc_chase();
    }
    t.resolve_automation(pos, n, false, true);
    cur.buf.clear_range(0, n);
    cur.midi.clear();
    let block = ChainBlock {
        n,
        start: pos,
        playing: true,
        flush: jumped,
        chase,
        run_fx: true,
        rate: transport.sample_rate(),
        tempo_map: &tempo_map,
        fx_transport: plugin_transport_at(transport, pos, true),
        measure,
    };
    render_chain(t, &mut cur.buf, &mut cur.midi, &block);
    let chain_bypassed = t.chain_was_bypassed();
    let (buf, pre_fx) = (&cur.buf, t.pre_fx_buffer());
    // SAFETY: the caller holds the slot, so this thread is its producer.
    let pushed = unsafe {
        slot.push(|b| {
            b.pos = pos;
            b.n = n;
            b.tempo_generation = tempo_generation;
            b.epoch = epoch;
            b.chain_bypassed = chain_bypassed;
            copy_channels(&mut b.pre_fx, pre_fx, n);
            copy_channels(&mut b.pre_fader, buf, n);
        })
    };
    debug_assert!(
        pushed,
        "the room was checked above, and only this thread writes"
    );
    cur.next = (transport.advanced(pos, n as i32), n);
    let took = started.map_or(0, |t0| crate::perf::ns(t0.elapsed()));
    if measure {
        t.perf.task.add(took);
    }
    Some(took)
}
