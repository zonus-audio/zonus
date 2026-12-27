//! One track's share of a block, as a task: it pulls what its
//! sources give it (`BlockPlan`), adds its monitored input, gathers its MIDI, runs its clips and its
//! chain, and publishes its pre-fader and post-fader outputs. It writes nothing but its own track,
//! buffers and event list, which is what lets tasks whose sources are done run at the same time.
//! What the serial engine did beside that in its loop -- MIDI OUT, the freeze tap, the hardware
//! sends, the master mix -- is the block's epilogue (`engine_render.rs`).

use zonus_plugin_api::{EventList, Transport as PluginTransport};

use crate::block_plan::{BlockPlan, Feed};
use crate::buffer::AudioBuffer;
use crate::engine_routing::{add_send, add_to_parent, effective_send, feed_sidechain};
use crate::midi_input::fill_from;
use crate::midi_schedule::append_all_notes_off;
use crate::pan_law::PanLaw;
use crate::track::{SendTap, Track};
use crate::types::SampleCount;
use zonus_model::tempo_map::TempoMap;

/// What every task of one block reads and nobody writes while they run.
pub(crate) struct BlockCtx<'a> {
    pub n: usize,
    pub offline: bool,
    pub counting_in: bool,
    pub recording: bool,
    pub playing: bool,
    pub flush: bool,
    pub chase: bool,
    pub start: SampleCount,
    pub any_solo: bool,
    pub law: PanLaw,
    pub run_fx: bool,
    pub rate: f64,
    pub tempo_map: &'a TempoMap,
    pub fx_transport: PluginTransport,
    pub inputs: &'a [&'a [f32]],
    /// This block's MIDI events, by source (`MidiSources::blocks`).
    pub midi_blocks: &'a [EventList],
    pub soloed_by_folder: &'a [bool],
    pub plan: &'a BlockPlan,
    /// Whether the tasks and their devices are timed (the performance panel is open).
    pub measure: bool,
    /// The tracks rendered ahead, live only (`anticipation.rs`).
    pub ahead: Option<crate::anticipation::Pull<'a>>,
}

/// What one track's chain renders in a block: its MIDI and clips, then its FX up to the pre-fader
/// point. The callback's task and the render-ahead side both render through `render_chain`, so a
/// chain rendered ahead is the chain rendered live.
pub(crate) struct ChainBlock<'a> {
    pub n: usize,
    pub start: SampleCount,
    /// The transport plays and the track is not silenced by a solo.
    pub playing: bool,
    pub flush: bool,
    pub chase: bool,
    pub run_fx: bool,
    pub rate: f64,
    pub tempo_map: &'a TempoMap,
    pub fx_transport: PluginTransport,
    pub measure: bool,
}

/// Track `t`'s chain for `b` into `buf`, onto the MIDI already in `midi` (its live sources): the
/// audition, the releases a halt or a silenced track owes, the chase, the clips, the controllers,
/// then the clips' audio and the FX before pan.
pub(crate) fn render_chain(
    t: &mut Track,
    buf: &mut AudioBuffer,
    midi: &mut EventList,
    b: &ChainBlock<'_>,
) {
    t.drain_preview_into(midi);
    if b.flush {
        append_all_notes_off(midi, 0);
    }
    if t.midi_went_inactive(b.playing) {
        append_all_notes_off(midi, 0);
    }
    if b.chase {
        t.chase_midi_clips(b.tempo_map, b.rate, b.start, midi);
    }
    t.render_midi_clips(b.tempo_map, b.rate, b.start, b.n, b.playing, midi);
    if !midi.is_empty() {
        t.params().note_midi_activity();
    }
    if t.has_cc_captures() {
        t.take_captured_ccs(midi);
    }
    if t.has_cc_automation() {
        t.inject_automated_ccs(midi);
    }
    t.set_fx_transport(b.fx_transport);
    t.measure = b.measure;
    t.process_pre_fader(buf, b.n, midi, b.start, b.playing, b.run_fx);
}

/// The per-track state of one block, reached by index from the tasks.
///
/// The one rule that makes it sound: while a block runs, slot `i` is touched mutably only by track
/// `i`'s task, and a slot is read by another task only after its own task completed (the scheduler
/// hands a task out once every source in its plan is done, with release/acquire on the hand-over).
/// The slices outlive the block: they are the engine's, borrowed for the length of `render_block`.
pub(crate) struct Slots {
    tracks: *mut Track,
    post: *mut AudioBuffer,
    pre: *mut AudioBuffer,
    midi: *mut EventList,
    len: usize,
}

// SAFETY: see the rule above; every track, buffer and event list is `Send`, and no two threads
// reach the same slot mutably, or one mutably while another reads it.
unsafe impl Sync for Slots {}
unsafe impl Send for Slots {}

impl Slots {
    pub(crate) fn new(
        tracks: &mut [Track],
        post: &mut [AudioBuffer],
        pre: &mut [AudioBuffer],
        midi: &mut [EventList],
    ) -> Self {
        let len = tracks.len();
        assert!(post.len() == len && pre.len() == len && midi.len() == len);
        Self {
            tracks: tracks.as_mut_ptr(),
            post: post.as_mut_ptr(),
            pre: pre.as_mut_ptr(),
            midi: midi.as_mut_ptr(),
            len,
        }
    }

    /// Track `i`'s own state, for its task.
    ///
    /// # Safety
    /// Only from track `i`'s task, while it runs.
    // `&self` hands out `&mut`: the slots are raw pointers, and the scheduler, not the borrow
    // checker, keeps two tasks off one slot.
    #[allow(clippy::mut_from_ref)]
    unsafe fn own(
        &self,
        i: usize,
    ) -> (
        &mut Track,
        &mut AudioBuffer,
        &mut AudioBuffer,
        &mut EventList,
    ) {
        assert!(i < self.len);
        unsafe {
            (
                &mut *self.tracks.add(i),
                &mut *self.post.add(i),
                &mut *self.pre.add(i),
                &mut *self.midi.add(i),
            )
        }
    }

    /// Source `j`'s published state: the track, its post-fader and its pre-fader outputs.
    ///
    /// # Safety
    /// Only once `j`'s task has completed this block (or `j` is not a task), and with the
    /// completion visible to the calling thread.
    unsafe fn done(&self, j: usize) -> (&Track, &AudioBuffer, &AudioBuffer) {
        assert!(j < self.len);
        unsafe { (&*self.tracks.add(j), &*self.post.add(j), &*self.pre.add(j)) }
    }
}

/// Track `i`'s task; how long it took in ns when the block is measured, else 0.
///
/// # Safety
/// The scheduler's contract on `Slots`: called once per block for `i`, after every source in
/// `ctx.plan.inputs_of(i)` completed, and never while another call for `i` runs.
pub(crate) unsafe fn render_track(ctx: &BlockCtx<'_>, slots: &Slots, i: usize) -> u64 {
    let started = ctx.measure.then(std::time::Instant::now);
    let n = ctx.n;
    // SAFETY: this is track i's task.
    let (t, buf, pre, midi) = unsafe { slots.own(i) };

    // What the sources give it, in the serial engine's order (the buffers were cleared by the
    // block's prologue).
    for c in ctx.plan.inputs_of(i) {
        // SAFETY: a source in the plan has completed (the contract above).
        let (src, src_post, src_pre) = unsafe { slots.done(c.src) };
        let tapped = |tap: SendTap| match tap {
            SendTap::PreFx => src.pre_fx_buffer(),
            SendTap::PreFader => src_pre,
            SendTap::PostFader => src_post,
        };
        match c.feed {
            Feed::Parent => {
                if src.params().master_send() {
                    add_to_parent(buf, src_post, src, n);
                }
            }
            Feed::Send(k) => {
                let mut snd = effective_send(&src.sends()[k], k, src.automated_sends());
                // A control dragging it outranks the envelope: the hand is on it.
                let (g, p) = src.params().send_live(k);
                snd.gain = g.unwrap_or(snd.gain);
                snd.pan = p.unwrap_or(snd.pan);
                if !snd.mute {
                    add_send(buf, tapped(snd.tap), &snd, n, ctx.law);
                }
            }
            Feed::Sidechain { slot, tap } => feed_sidechain(t, slot, tapped(tap), n),
        }
    }

    let self_active = {
        let p = t.params();
        !(ctx.any_solo
            && !p.is_soloed()
            && !p.is_vca_soloed()
            && !ctx.soloed_by_folder[i]
            && !p.is_solo_safe())
    };
    // The input, when the track monitors it (or is armed while recording or counting in).
    if !ctx.inputs.is_empty() && self_active {
        let p = t.params();
        let auto = (ctx.recording || ctx.counting_in) && p.is_armed();
        if (p.is_monitoring() || auto) && p.has_audio_input() {
            crate::live::add_input(buf, p, ctx.inputs, n);
        }
    }

    // Rendered ahead: its chain's block is pulled, and only the fader runs here. A solo that
    // silences it silences the whole of it.
    if let Some(slot) = ctx.ahead.as_ref().and_then(|a| a.slot_ahead(i)) {
        midi.clear();
        let pull = ctx.ahead.as_ref().expect("a slot comes from the pull");
        pull.pull_into(slot, ctx, t, buf, self_active);
        copy_channels(pre, buf, n);
        t.apply_fader(buf, n, ctx.law);
        // Its chain's time is counted where it ran; this is what the block waited for.
        return started.map_or(0, |t0| {
            let took = crate::perf::ns(t0.elapsed());
            t.perf
                .last_ns
                .store(took, std::sync::atomic::Ordering::Relaxed);
            took
        });
    }

    // MIDI: the sources, then the chain's own (a take's capture of what it hears is the
    // prologue's).
    midi.clear();
    if !ctx.offline {
        fill_from(ctx.midi_blocks, t, midi);
    }
    let fed = ctx
        .plan
        .inputs_of(i)
        .iter()
        .any(|c| !matches!(c.feed, Feed::Sidechain { .. }));
    let by_hand = !midi.is_empty() || t.params().is_auditioning();
    t.resolve_solo_cut(self_active, fed, by_hand);
    let chain = ChainBlock {
        n,
        start: ctx.start,
        playing: ctx.playing && self_active,
        flush: ctx.flush,
        chase: ctx.chase,
        run_fx: ctx.run_fx,
        rate: ctx.rate,
        tempo_map: ctx.tempo_map,
        fx_transport: ctx.fx_transport,
        measure: ctx.measure,
    };
    render_chain(t, buf, midi, &chain);
    t.apply_solo_cut(buf, n);
    copy_channels(pre, buf, n);
    t.apply_fader(buf, n, ctx.law);
    started.map_or(0, |t0| {
        let took = crate::perf::ns(t0.elapsed());
        t.perf.task.add(took);
        t.perf
            .last_ns
            .store(took, std::sync::atomic::Ordering::Relaxed);
        took
    })
}

/// `src`'s first `n` samples into `dest`, channel for channel (the two are as wide).
pub(crate) fn copy_channels(dest: &mut AudioBuffer, src: &AudioBuffer, n: usize) {
    for ch in 0..dest.num_channels().min(src.num_channels()) {
        dest.channel_mut(ch)[..n].copy_from_slice(&src.channel(ch)[..n]);
    }
}
