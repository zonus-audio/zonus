//! Anticipative processing: a track whose chain depends on nothing live has its chain rendered ahead, on threads of its own
//! (`ahead_runner.rs`), and the callback pulls each block from a ring and runs only the fader.
//!
//! The callback never touches a track another thread renders. Each track that can be rendered
//! ahead has a SHELL -- its routing, sends and mixer lanes, sharing its parameters, no clips and no
//! FX (`Track::shell`). While the track is ahead the shell stands in the engine's track list and
//! the real track in its slot here, where only the render-ahead side reaches it; going live, the
//! two are swapped back (a move, no allocation).
//!
//! A slot is LIVE (the callback owns the real track) or AHEAD (the render-ahead side does). The
//! render-ahead side marks the slot `busy` before it checks for AHEAD and clears it when its block
//! is done; the callback stores LIVE and then waits while the slot is busy. Both sequentially
//! consistent, the Dekker pattern the worker pool uses, so the callback takes a track back after
//! one block of its chain at most.

use std::cell::UnsafeCell;
use std::sync::atomic::{AtomicBool, AtomicU8, AtomicU64, AtomicUsize, Ordering};
use std::time::{Duration, Instant};

use zonus_plugin_api::EventList;

use crate::ahead_runner::AheadShared;
use crate::audio_clip::AudioClip;
use crate::buffer::AudioBuffer;
use crate::dag::Backoff;
use crate::engine::Engine;
use crate::track::{AutomationScope, PathPoint, Track};
use crate::track_task::{BlockCtx, copy_channels};
use crate::types::SampleCount;

const LIVE: u8 = 0;
const AHEAD: u8 = 1;

/// One block of a chain rendered ahead, with what it was rendered for.
pub(crate) struct RingBlock {
    pub(crate) pos: SampleCount,
    pub(crate) n: usize,
    pub(crate) tempo_generation: u32,
    pub(crate) epoch: u64,
    /// Whether the chain's bypass was on when the block was rendered: once it is heard, what the
    /// callback crossfades from should the track come back (`Slot::heard_bypassed`).
    pub(crate) chain_bypassed: bool,
    pub(crate) pre_fx: AudioBuffer,
    pub(crate) pre_fader: AudioBuffer,
}

/// The render-ahead side's own state for one slot, touched only while it holds the slot, and by
/// the callback only while the slot is LIVE (a handover sets where it starts).
pub(crate) struct Cursor {
    /// The slot's epoch it renders for; another one sends it back to the callback's position.
    pub(crate) epoch: u64,
    /// The block it renders next: its position and length.
    pub(crate) next: (SampleCount, usize),
    /// The transport edge as this track last saw it, for its MIDI's flush and chase.
    pub(crate) was_playing: bool,
    pub(crate) next_expected: SampleCount,
    pub(crate) buf: AudioBuffer,
    pub(crate) midi: EventList,
}

/// One track that can be rendered ahead.
pub(crate) struct Slot {
    /// Its index in the stage's tracks.
    pub(crate) track: usize,
    state: AtomicU8,
    pub(crate) busy: AtomicBool,
    /// Bumped by the callback when what the ring holds is not what it plays (a locate, a stop, a
    /// tempo change) and at a handover: a block of an older epoch is dropped.
    pub(crate) epoch: AtomicU64,
    /// The track's chain switches (`TrackParams::chain_switches`) when it was handed over: the
    /// ring holds what the chain played then, so a bypass switched since takes the track back.
    /// Callback only.
    chain_switches: std::sync::atomic::AtomicU32,
    /// Whether the chain's bypass was on in the last block the callback heard of it (at the
    /// handover, the track's own). The render-ahead side runs on past it -- with a bypass switched
    /// meanwhile, its graph already holds the new setting -- so a track taken back has this put
    /// into its graph again, and the block that switches crossfades as the callback would have.
    /// Callback only.
    heard_bypassed: AtomicBool,
    /// A single-producer, single-consumer ring: the render-ahead side writes, the callback reads.
    blocks: Box<[UnsafeCell<RingBlock>]>,
    read: AtomicUsize,
    written: AtomicUsize,
    /// The shell while the track is live, the real track while it is ahead.
    pub(crate) other: UnsafeCell<Track>,
    pub(crate) cursor: UnsafeCell<Cursor>,
}

impl Slot {
    pub(crate) fn is_ahead(&self) -> bool {
        self.state.load(Ordering::Relaxed) == AHEAD
    }

    /// The render-ahead side's check, once it has marked the slot busy.
    pub(crate) fn is_ahead_for_render(&self) -> bool {
        self.state.load(Ordering::SeqCst) == AHEAD
    }

    pub(crate) fn capacity(&self) -> usize {
        self.blocks.len()
    }

    /// Blocks written and not yet read.
    pub(crate) fn fill(&self) -> usize {
        self.written
            .load(Ordering::Acquire)
            .wrapping_sub(self.read.load(Ordering::Acquire))
    }

    /// The producer's next block, filled by `write`, then published; false when the ring is full.
    ///
    /// # Safety
    /// Only from the render-ahead side, while it holds the slot.
    pub(crate) unsafe fn push(&self, write: impl FnOnce(&mut RingBlock)) -> bool {
        let w = self.written.load(Ordering::Relaxed);
        if w.wrapping_sub(self.read.load(Ordering::Acquire)) >= self.blocks.len() {
            return false;
        }
        // SAFETY: the slot `w` is outside what the consumer may read until `written` moves past it.
        write(unsafe { &mut *self.blocks[w % self.blocks.len()].get() });
        self.written.store(w.wrapping_add(1), Ordering::Release);
        true
    }

    /// The oldest unread block. Callback only.
    fn front(&self) -> Option<&RingBlock> {
        let r = self.read.load(Ordering::Relaxed);
        if r == self.written.load(Ordering::Acquire) {
            return None;
        }
        // SAFETY: published by the producer (acquire above), not reused until `read` moves on.
        Some(unsafe { &*self.blocks[r % self.blocks.len()].get() })
    }

    fn pop(&self) {
        let r = self.read.load(Ordering::Relaxed);
        self.read.store(r.wrapping_add(1), Ordering::Release);
    }

    /// Everything unread dropped. Callback only, while the slot is LIVE.
    fn drain(&self) {
        self.read
            .store(self.written.load(Ordering::Acquire), Ordering::Release);
    }
}

/// The tracks of one stage that can be rendered ahead, and their rings. Built with the stage on the
/// message thread; reached by the callback and, through `AheadShared::current`, the render-ahead
/// side.
pub struct AheadStage {
    pub(crate) slots: Vec<Slot>,
    /// Per track of the stage, its slot.
    slot_of: Vec<Option<usize>>,
    /// How far ahead the chains are rendered, in samples.
    pub(crate) lookahead: SampleCount,
    /// The render-ahead side's order for a round (its own scratch).
    pub(crate) order: UnsafeCell<Vec<usize>>,
}

// SAFETY: the protocol in the module comment: a slot's track, cursor and ring blocks are reached
// mutably by one side at a time (LIVE/AHEAD with `busy`), the ring by its one producer and one
// consumer, `order` by the render-ahead side's main thread; everything else is atomic or fixed.
unsafe impl Sync for AheadStage {}
unsafe impl Send for AheadStage {}

impl std::fmt::Debug for AheadStage {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "AheadStage({} slots)", self.slots.len())
    }
}

/// Whether track `i` of `tracks` can ever be rendered ahead (§2, what the build fixes): not the
/// master or a VCA, at least one device or a clip played through the real-time stretcher, nothing
/// received from another track, no tree anchored beside the fader, no lane played by a controller.
pub(crate) fn can_anticipate(tracks: &[Track], i: usize) -> bool {
    let t = &tracks[i];
    if t.is_master() || t.is_vca() || t.box_id().is_nil() || !t.cc_captures().is_empty() {
        return false;
    }
    let devices: usize = (0..t.num_fx_trees())
        .filter_map(|k| t.fx_tree_graph(k))
        .map(|g| g.slots.len())
        .sum();
    let pre_pan = t
        .fx_trees
        .iter()
        .all(|tree| tree.tap == PathPoint::PrePan && tree.ret == PathPoint::PrePan);
    let no_sidechain = (0..t.num_sidechain_slots()).all(|s| t.sidechain_source(s).is_nil());
    let id = t.box_id();
    let receives = tracks
        .iter()
        .any(|o| o.parent_box_id() == id || o.sends().iter().any(|s| s.target == id));
    (devices > 0 || stretches(t)) && pre_pan && no_sidechain && !receives
}

/// Whether a clip of `t`, or of one of its comps' lanes, plays through the real-time stretcher: a
/// vocoder pass a hop at a time, worth moving off the callback as a device is (Europe's six
/// follow-tempo drum clips cost up to 0.7 ms of a 0.67 ms block on one thread).
fn stretches(t: &Track) -> bool {
    t.clips().iter().any(AudioClip::is_realtime_stretched)
        || t.comp_groups()
            .iter()
            .flat_map(|g| g.lanes())
            .flatten()
            .any(AudioClip::is_realtime_stretched)
}

impl AheadStage {
    /// The rings and shells for `tracks` (prepared for `sample_rate` and `max_block`), rendering
    /// `lookahead` samples ahead; none when no track can be. Allocates: message thread.
    pub(crate) fn build(
        tracks: &[Track],
        sample_rate: f64,
        max_block: usize,
        lookahead: SampleCount,
    ) -> Option<Box<Self>> {
        let block = max_block.max(1);
        if lookahead <= 0 {
            return None;
        }
        // The lookahead in blocks, one being read and one being written.
        let capacity = (lookahead as usize).div_ceil(block) + 2;
        let mut slot_of = vec![None; tracks.len()];
        let mut slots = Vec::new();
        for i in (0..tracks.len()).filter(|&i| can_anticipate(tracks, i)) {
            let t = &tracks[i];
            let ch = t.num_channels() as usize;
            let blocks = (0..capacity)
                .map(|_| {
                    UnsafeCell::new(RingBlock {
                        pos: 0,
                        n: 0,
                        tempo_generation: 0,
                        epoch: u64::MAX,
                        chain_bypassed: false,
                        pre_fx: AudioBuffer::new(ch, block),
                        pre_fader: AudioBuffer::new(ch, block),
                    })
                })
                .collect();
            slot_of[i] = Some(slots.len());
            slots.push(Slot {
                track: i,
                state: AtomicU8::new(LIVE),
                busy: AtomicBool::new(false),
                epoch: AtomicU64::new(0),
                chain_switches: std::sync::atomic::AtomicU32::new(0),
                heard_bypassed: AtomicBool::new(false),
                blocks,
                read: AtomicUsize::new(0),
                written: AtomicUsize::new(0),
                other: UnsafeCell::new(t.shell(sample_rate, block)),
                cursor: UnsafeCell::new(Cursor {
                    epoch: 0,
                    next: (0, 0),
                    was_playing: false,
                    next_expected: 0,
                    buf: AudioBuffer::new(ch, block),
                    midi: EventList::with_capacity(crate::fx_graph::EVENT_CAPACITY),
                }),
            });
        }
        if slots.is_empty() {
            return None;
        }
        let n = slots.len();
        Some(Box::new(Self {
            slots,
            slot_of,
            lookahead,
            order: UnsafeCell::new(Vec::with_capacity(n)),
        }))
    }

    /// What the rings hold, in bytes, for the memory figures.
    pub(crate) fn bytes(&self) -> u64 {
        let buffer = |b: &AudioBuffer| (b.num_channels() * b.num_samples() * 4) as u64;
        self.slots
            .iter()
            .map(|s| {
                s.blocks
                    .iter()
                    // SAFETY: a size read on the message thread before the stage is handed over.
                    .map(|b| unsafe { buffer(&(*b.get()).pre_fx) + buffer(&(*b.get()).pre_fader) })
                    .sum::<u64>()
            })
            .sum()
    }

    /// Track `i`'s slot, when it has one and is rendered ahead this block.
    fn slot_ahead(&self, i: usize) -> Option<&Slot> {
        let k = (*self.slot_of.get(i)?)?;
        let s = &self.slots[k];
        s.is_ahead().then_some(s)
    }

    /// Slot `k`'s track handed to the render-ahead side, starting with this block (`start`, `n`);
    /// the transport edge it continues from is the serial engine's before this block. Callback.
    fn hand_over(
        &self,
        k: usize,
        tracks: &mut [Track],
        start: SampleCount,
        n: usize,
        edge: (bool, SampleCount),
    ) {
        let slot = &self.slots[k];
        let switches = tracks[slot.track].params().chain_switches();
        slot.chain_switches.store(switches, Ordering::Relaxed);
        slot.heard_bypassed
            .store(tracks[slot.track].chain_was_bypassed(), Ordering::Relaxed);
        // SAFETY: the slot is LIVE: the render-ahead side touches neither (module comment).
        let (other, cur) = unsafe { (&mut *slot.other.get(), &mut *slot.cursor.get()) };
        std::mem::swap(&mut tracks[slot.track], other);
        tracks[slot.track].take_fader_state(other);
        other.automation_scope = AutomationScope::Chain;
        // Its chain runs on under a solo from here: what it holds when it comes back is not a
        // hand-played note's tail.
        other.played_by_hand = false;
        slot.drain();
        let epoch = slot.epoch.load(Ordering::Relaxed) + 1;
        slot.epoch.store(epoch, Ordering::Relaxed);
        cur.epoch = epoch;
        cur.next = (start, n);
        (cur.was_playing, cur.next_expected) = edge;
        other.perf.ahead.store(true, Ordering::Relaxed);
        slot.state.store(AHEAD, Ordering::SeqCst);
    }

    /// Slot `k`'s track back in the callback: once the render-ahead side has let go of it (one
    /// block of its chain at most). Callback.
    fn take_back(&self, k: usize, tracks: &mut [Track]) {
        let slot = &self.slots[k];
        slot.state.store(LIVE, Ordering::SeqCst);
        let mut wait = Backoff::default();
        while slot.busy.load(Ordering::SeqCst) {
            wait.snooze();
        }
        // SAFETY: LIVE and not busy: the render-ahead side has let go and will not come back.
        let other = unsafe { &mut *slot.other.get() };
        other.automation_scope = AutomationScope::All;
        other.take_fader_state(&tracks[slot.track]);
        // What it rendered past the last block heard is dropped, the bypass it ended in with it.
        other.set_chain_was_bypassed(slot.heard_bypassed.load(Ordering::Relaxed));
        std::mem::swap(&mut tracks[slot.track], other);
        slot.drain();
        tracks[slot.track]
            .perf
            .ahead
            .store(false, Ordering::Relaxed);
    }
}

/// What a block's tasks need to pull the tracks rendered ahead.
pub(crate) struct Pull<'a> {
    stage: &'a AheadStage,
    shared: &'a AheadShared,
    tempo_generation: u32,
    /// How many blocks' length a pull waits (`LiveShared::set_anticipation_patience`).
    patience: u32,
}

impl<'a> Pull<'a> {
    pub(crate) fn new(
        stage: &'a AheadStage,
        shared: &'a AheadShared,
        tempo_generation: u32,
        patience: u32,
    ) -> Self {
        Self {
            stage,
            shared,
            tempo_generation,
            patience,
        }
    }

    /// Track `i`'s slot, when it is rendered ahead this block.
    pub(crate) fn slot_ahead(&self, i: usize) -> Option<&'a Slot> {
        self.stage.slot_ahead(i)
    }

    /// The block `ctx` plays, out of `slot`'s ring: the pre-fader output into `buf`, the pre-FX
    /// snapshot into the shell's. A block that does not match is dropped; none ready, the
    /// render-ahead side is woken and waited for, at most the block's own length times the
    /// patience -- then the track is silent this block and counted late. `active` false (a solo silences it): silence, the
    /// block consumed all the same.
    pub(crate) fn pull_into(
        &self,
        slot: &Slot,
        ctx: &BlockCtx<'_>,
        shell: &mut Track,
        buf: &mut AudioBuffer,
        active: bool,
    ) {
        let n = ctx.n;
        let mut started: Option<Instant> = None;
        let budget =
            Duration::from_secs_f64(f64::from(self.patience) * n as f64 / ctx.rate.max(1.0));
        let (mut mismatched, mut bumped) = (false, false);
        let mut wait = Backoff::default();
        loop {
            let epoch = slot.epoch.load(Ordering::Relaxed);
            if let Some(b) = slot.front() {
                let wanted = b.epoch == epoch
                    && b.pos == ctx.start
                    && b.n == n
                    && b.tempo_generation == self.tempo_generation;
                if wanted {
                    if active {
                        copy_channels(buf, &b.pre_fader, n);
                        copy_channels(&mut shell.pre_fx_buffer, &b.pre_fx, n);
                    } else {
                        shell.pre_fx_buffer.clear_range(0, n);
                    }
                    slot.heard_bypassed
                        .store(b.chain_bypassed, Ordering::Relaxed);
                    slot.pop();
                    shell
                        .perf
                        .ahead_fill
                        .store(slot.fill() as u32, Ordering::Relaxed);
                    return;
                }
                mismatched |= b.epoch == epoch;
                slot.pop();
                continue;
            }
            // What it holds is not what plays: the render-ahead side starts again from here.
            let bump = mismatched && !bumped;
            if bump {
                slot.epoch.store(epoch + 1, Ordering::Release);
                bumped = true;
            }
            // Woken as the wait begins and after a bump; it parks only with nothing to render.
            if bump || started.is_none() {
                self.shared.wake();
            }
            let t0 = *started.get_or_insert_with(Instant::now);
            if t0.elapsed() >= budget {
                shell.pre_fx_buffer.clear_range(0, n);
                shell.perf.late.fetch_add(1, Ordering::Relaxed);
                shell.perf.ahead_fill.store(0, Ordering::Relaxed);
                return;
            }
            wait.snooze();
        }
    }
}

impl Engine {
    /// The tracks handed between the callback and the render-ahead side for this block (`start`,
    /// `n`), before anything of the block runs: ahead while the transport plays and nothing about
    /// a track needs it live (§2), live otherwise. Then the render-ahead side is told where the
    /// callback is, and woken. Live only; nothing without a render-ahead side or anything to
    /// render ahead.
    pub(crate) fn anticipate(&mut self, start: SampleCount, n: usize, playing: bool) {
        let (Some(runner), Some(stage)) = (self.ahead.as_deref(), self.ahead_stage.as_deref())
        else {
            return;
        };
        let shared = runner.shared();
        shared.publish_head(start, n);
        let allowed = playing && !self.devices_paused;
        let edge = (self.was_playing, self.next_expected);
        for k in 0..stage.slots.len() {
            let slot = &stage.slots[k];
            let params = self.tracks[slot.track].params();
            // The shell shares the track's parameters: a bypass switched since the handover means
            // the ring holds the other setting, so the track comes back for a block and goes again.
            let stale = slot.is_ahead()
                && params.chain_switches() != slot.chain_switches.load(Ordering::Relaxed);
            let want = allowed
                && !params.must_render_live()
                && self.tracks[slot.track].preview_release.is_none()
                && !stale;
            match (slot.is_ahead(), want) {
                (false, true) => stage.hand_over(k, &mut self.tracks, start, n, edge),
                (true, false) => stage.take_back(k, &mut self.tracks),
                _ => {}
            }
        }
        shared.wake();
    }

    /// Every track rendered ahead back in the callback: before the stage is replaced, the DSP
    /// reset, the devices paused, or anything else touches the tracks. Callback (or the message
    /// thread while it holds the engine).
    pub(crate) fn reclaim_ahead(&mut self) {
        let Some(stage) = self.ahead_stage.as_deref() else {
            return;
        };
        for k in 0..stage.slots.len() {
            if stage.slots[k].is_ahead() {
                stage.take_back(k, &mut self.tracks);
            }
        }
    }

    /// The render-ahead side told which stage plays now, and the old one let go of by it before
    /// this returns (so it may be dropped). After `reclaim_ahead` and the swap.
    pub(crate) fn publish_ahead_stage(&self) {
        if let Some(runner) = self.ahead.as_deref() {
            runner.shared().replace_stage(self.ahead_stage.as_deref());
        }
    }

    /// How many tracks are rendered ahead this block.
    pub fn tracks_ahead(&self) -> usize {
        self.ahead_stage
            .as_deref()
            .map_or(0, |s| s.slots.iter().filter(|s| s.is_ahead()).count())
    }
}
