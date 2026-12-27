//! What a live block adds to the shared render (the device half of the C++ `renderBlock`): the
//! count-in, the capture into the takes being recorded, the input on the tracks that monitor it, and
//! after the mix the stages only a listener needs -- the de-clicker, the browser's preview and the
//! monitor section (mono, dim). The device callback around it is `live_callback.rs`.
//!
//! The tracks and every buffer sized for them travel together as a `Stage`: the message thread
//! builds one, the audio thread swaps it in at block start and hands the old one back to be dropped
//! where dropping is allowed. That replaces C++'s try-lock on the track vector, which skipped a block.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicI32, AtomicI64, AtomicU64, Ordering};

use zonus_dsp::LoudnessReadings;

use crate::buffer::AudioBuffer;
use crate::engine::Engine;
use crate::level_meter::{CorrelationMeter, LevelMeter};
use crate::midi_recorder::MidiRecorderInput;
use crate::recorder::RecorderInput;
use crate::track::Track;
use crate::track_params::TrackParams;
use crate::types::{MAX_TRACK_CHANNELS, MIN_TRACK_CHANNELS, SampleCount};

/// The most device channels one stream carries into or out of the engine.
pub const MAX_IO_CHANNELS: usize = 64;

const R: Ordering = Ordering::Relaxed;

/// The live state the message thread and the audio thread share.
#[derive(Debug)]
pub struct LiveShared {
    counting_in: AtomicBool,
    /// Where a count-in turns into recording.
    record_start_target: AtomicI64,
    /// The timeline position of the first captured sample of the takes; -1 until one is written.
    capture_anchor: AtomicI64,
    mono: AtomicBool,
    dim: AtomicBool,
    /// How many outputs the master bus has; 0 until one is resolved, and then the mix goes to the
    /// device's first channels.
    master_out_count: AtomicI32,
    master_out: [AtomicI32; MAX_TRACK_CHANNELS as usize],
    xruns: AtomicU64,
    /// The device's inputs, always live, so a signal shows before anything is armed.
    input_meter: LevelMeter,
    output_meter: LevelMeter,
    /// The master output's correlation, measured live after the master bus (never offline).
    correlation: CorrelationMeter,
    /// What the engine's loudness meter reads, the same place and the same rule.
    loudness: Loudness,
    /// The click's own outputs (combined channels), -1 for the monitor mix.
    click_out: [AtomicI32; 2],
    /// How many blocks rendered their tracks on several threads.
    parallel_blocks: AtomicU64,
    /// How many blocks' length the callback waits for a block rendered ahead before the track
    /// plays silent for it (`set_anticipation_patience`).
    anticipation_patience: std::sync::atomic::AtomicU32,
    /// What the performance panel reads (`perf.rs`).
    perf: crate::perf::PerfShared,
}

/// The loudness readings, shown by `Debug` as their momentary and integrated values.
struct Loudness(Arc<LoudnessReadings>);

impl std::fmt::Debug for Loudness {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Loudness")
            .field("momentary", &self.0.momentary_lufs())
            .field("integrated", &self.0.integrated_lufs())
            .finish()
    }
}

impl Default for LiveShared {
    fn default() -> Self {
        // Readings nobody feeds: a meter's, the meter itself let go.
        Self::with_loudness(Arc::clone(zonus_dsp::LoudnessMeter::new().readings()))
    }
}

impl LiveShared {
    /// Shared state whose loudness readings are `loudness`: the engine's meter's.
    pub(crate) fn with_loudness(loudness: Arc<LoudnessReadings>) -> Self {
        Self {
            counting_in: AtomicBool::new(false),
            record_start_target: AtomicI64::new(0),
            capture_anchor: AtomicI64::new(-1),
            mono: AtomicBool::new(false),
            dim: AtomicBool::new(false),
            master_out_count: AtomicI32::new(0),
            master_out: std::array::from_fn(|_| AtomicI32::new(-1)),
            xruns: AtomicU64::new(0),
            input_meter: LevelMeter::default(),
            output_meter: LevelMeter::default(),
            correlation: CorrelationMeter::default(),
            loudness: Loudness(loudness),
            click_out: [AtomicI32::new(-1), AtomicI32::new(-1)],
            parallel_blocks: AtomicU64::new(0),
            anticipation_patience: std::sync::atomic::AtomicU32::new(1),
            perf: crate::perf::PerfShared::default(),
        }
    }
}

impl LiveShared {
    /// How many blocks so far rendered their tracks on several threads: what a test checks it
    /// measured the pool.
    pub fn parallel_blocks(&self) -> u64 {
        self.parallel_blocks.load(Ordering::Relaxed)
    }
    /// What the performance panel reads.
    pub fn perf(&self) -> &crate::perf::PerfShared {
        &self.perf
    }
    /// How many blocks' length the callback waits for a block rendered ahead that is not ready,
    /// before the track plays silent for that block and is counted late: 1 by default, the most a
    /// device leaves. A test on a machine loaded by
    /// other tests waits longer, so a late block is not taken for a wrong one. Any thread.
    pub fn set_anticipation_patience(&self, blocks: u32) {
        self.anticipation_patience
            .store(blocks.max(1), Ordering::Relaxed);
    }
    pub(crate) fn anticipation_patience(&self) -> u32 {
        self.anticipation_patience.load(Ordering::Relaxed)
    }
    pub(crate) fn note_parallel_block(&self) {
        self.parallel_blocks.fetch_add(1, Ordering::Relaxed);
    }
    pub fn is_counting_in(&self) -> bool {
        self.counting_in.load(Ordering::Acquire)
    }
    pub(crate) fn set_counting_in(&self, on: bool) -> bool {
        self.counting_in.swap(on, Ordering::AcqRel)
    }
    pub(crate) fn set_record_start_target(&self, s: SampleCount) {
        self.record_start_target.store(s, Ordering::Release);
    }
    pub fn capture_anchor(&self) -> SampleCount {
        self.capture_anchor.load(Ordering::Acquire)
    }
    pub(crate) fn reset_capture_anchor(&self) {
        self.capture_anchor.store(-1, Ordering::Release);
    }
    /// Monitor only: the mix summed to mono after the meters, never in a file.
    pub fn set_mono(&self, on: bool) {
        self.mono.store(on, R);
    }
    pub fn is_mono(&self) -> bool {
        self.mono.load(R)
    }
    /// Monitor only: -20 dB.
    pub fn set_dim(&self, on: bool) {
        self.dim.store(on, R);
    }
    pub fn is_dim(&self) -> bool {
        self.dim.load(R)
    }
    /// The master bus's device outputs, in order (-1 unassigned); empty for the device's first
    /// channels. One output takes the mix's first pair summed.
    pub fn set_master_outputs(&self, channels: &[i32]) {
        let n = channels.len().min(self.master_out.len());
        for (slot, c) in self.master_out.iter().zip(channels).take(n) {
            slot.store(*c, R);
        }
        self.master_out_count.store(n as i32, Ordering::Release);
    }
    pub(crate) fn master_output(&self, k: usize) -> i32 {
        self.master_out[k].load(R)
    }
    pub(crate) fn master_output_count(&self) -> usize {
        self.master_out_count.load(Ordering::Acquire).max(0) as usize
    }
    /// Blocks the device dropped or repeated.
    pub fn xruns(&self) -> u64 {
        self.xruns.load(R)
    }
    pub(crate) fn note_xrun(&self) {
        self.xruns.fetch_add(1, R);
    }
    /// The master device's inputs' level (the satellites have their own devices' meters).
    pub fn input_meter(&self) -> &LevelMeter {
        &self.input_meter
    }
    /// What leaves on the master, every channel (C++ `AudioEngine::getOutputMeter`): after the
    /// master bus, before the click -- so the click does not inflate it -- and live only.
    pub fn output_meter(&self) -> &LevelMeter {
        &self.output_meter
    }

    /// The master output's correlation, -1..+1, smoothed (C++ `AudioEngine::getCorrelation`):
    /// measured after the master bus and before the click, live only -- a bounce is not what
    /// anybody listened to. Any thread.
    pub fn correlation(&self) -> f32 {
        self.correlation.read()
    }

    /// The click on its own output bus from now on (C++ `setMetronomeOutputChannels`): combined
    /// output channels, the device's then the satellites'; `left` -1 is the monitor mix, `right`
    /// -1 a mono bus. Any thread.
    pub fn set_click_outputs(&self, left: i32, right: i32) {
        self.click_out[0].store(left, Ordering::Release);
        self.click_out[1].store(right, Ordering::Release);
    }

    pub fn click_outputs(&self) -> (i32, i32) {
        (
            self.click_out[0].load(Ordering::Acquire),
            self.click_out[1].load(Ordering::Acquire),
        )
    }

    pub(crate) fn correlation_meter(&self) -> &CorrelationMeter {
        &self.correlation
    }

    /// The master output's BS.1770 loudness (C++ `AudioEngine::getLoudness`): momentary,
    /// short-term, integrated, the max holds and the range, measured where the correlation is.
    /// `reset_integrated` restarts the gated ones at the next block, as clicking the master meter
    /// does in C++. Any thread.
    pub fn loudness(&self) -> &Arc<LoudnessReadings> {
        &self.loudness.0
    }
}

/// The tracks and everything sized for them, swapped in whole.
pub struct Stage {
    pub(crate) tracks: Vec<Track>,
    pub(crate) track_buffers: Vec<AudioBuffer>,
    pub(crate) pre_fader_buffers: Vec<AudioBuffer>,
    pub(crate) track_midi: Vec<zonus_plugin_api::EventList>,
    pub(crate) plan: crate::block_plan::BlockPlan,
    pub(crate) schedule: crate::block_schedule::BlockSchedule,
    pub(crate) mix: AudioBuffer,
    pub(crate) order: Vec<usize>,
    pub(crate) in_degree: Vec<usize>,
    pub(crate) parent_index: Vec<Option<usize>>,
    pub(crate) soloed_by_folder: Vec<bool>,
    pub(crate) sc_readers: Vec<Vec<(usize, usize)>>,
    pub(crate) sample_rate: f64,
    pub(crate) max_block: usize,
    /// Which build these tracks are, so the devices whose processors they run can be dropped
    /// when they come back, and not before.
    pub(crate) generation: u64,
    /// Where their clips read streamed sources: what a loop's wrap asks for ahead.
    pub(crate) streams: Vec<crate::runtime_clips::StreamUse>,
    /// The tracks that can be rendered ahead, their shells and rings; none unless the handle's
    /// lookahead asked for them (`anticipate`).
    pub(crate) ahead: Option<Box<crate::anticipation::AheadStage>>,
}

impl Stage {
    /// `tracks` prepared for `sample_rate` and blocks up to `max_block`, with their buffers.
    /// Allocates: message thread.
    pub fn new(mut tracks: Vec<Track>, sample_rate: f64, max_block: usize) -> Self {
        let n = tracks.len();
        let block = max_block.max(1);
        if sample_rate > 0.0 {
            for t in &mut tracks {
                t.prepare(sample_rate, block);
            }
        }
        let buffers = || -> Vec<AudioBuffer> {
            tracks
                .iter()
                .map(|t| AudioBuffer::new(t.num_channels() as usize, block))
                .collect()
        };
        let (track_buffers, pre_fader_buffers) = (buffers(), buffers());
        let track_midi = (0..n)
            .map(|_| zonus_plugin_api::EventList::with_capacity(crate::fx_graph::EVENT_CAPACITY))
            .collect();
        let plan = crate::block_plan::BlockPlan::with_capacity_for(&tracks);
        let master_width = tracks
            .iter()
            .find(|t| t.is_master())
            .map_or(MIN_TRACK_CHANNELS, Track::num_channels);
        Self {
            track_buffers,
            pre_fader_buffers,
            track_midi,
            plan,
            schedule: crate::block_schedule::BlockSchedule::with_capacity(n),
            mix: AudioBuffer::new(master_width as usize, block),
            order: Vec::with_capacity(n),
            in_degree: vec![0; n],
            parent_index: vec![None; n],
            soloed_by_folder: vec![false; n],
            sc_readers: (0..n).map(|_| Vec::with_capacity(8)).collect(),
            tracks,
            sample_rate,
            max_block: block,
            generation: 0,
            streams: Vec::new(),
            ahead: None,
        }
    }

    /// The shells and rings for rendering this stage's tracks `lookahead` samples ahead.
    /// Allocates: message thread.
    pub fn anticipate(&mut self, lookahead: SampleCount) {
        self.ahead = crate::anticipation::AheadStage::build(
            &self.tracks,
            self.sample_rate,
            self.max_block,
            lookahead,
        );
    }

    pub fn tracks(&self) -> &[Track] {
        &self.tracks
    }
}

/// One take being captured: whose input, and the audio thread's end of its file (audio) or of its
/// event list (MIDI).
pub struct ActiveRecording {
    pub(crate) params: Arc<TrackParams>,
    pub(crate) input: Option<RecorderInput>,
    pub(crate) midi: Option<MidiRecorderInput>,
}

/// A MIDI take's capture: `events` is what `track` heard this block.
pub(crate) fn capture_midi(
    set: &mut Option<Box<RecordingSet>>,
    track: &Track,
    events: &zonus_plugin_api::EventList,
    block_start: SampleCount,
) {
    let Some(set) = set.as_deref_mut() else {
        return;
    };
    for rec in &mut set.recs {
        if let Some(m) = rec.midi.as_mut()
            && Arc::ptr_eq(&rec.params, track.params())
        {
            m.push(events, block_start);
        }
    }
}

/// Every take of one recording pass, handed to the audio thread whole.
#[derive(Default)]
pub struct RecordingSet {
    pub(crate) recs: Vec<ActiveRecording>,
}

impl Engine {
    /// Exchange the engine's tracks and buffers with `stage`'s. No allocation: the audio thread may.
    pub(crate) fn swap_stage(&mut self, s: &mut Stage) {
        // A clip edit can retire a track with its audition's Note Off still in the old queue.
        // The replacement can share the sounding processor, so it owes that release.
        for old in &self.tracks {
            if let Some(release) = old.preview_sounding.or(old.preview_release)
                && !old.box_id().is_nil()
                && let Some(new) = s.tracks.iter_mut().find(|t| t.box_id() == old.box_id())
            {
                new.preview_release = Some(release);
            }
        }
        std::mem::swap(&mut self.tracks, &mut s.tracks);
        std::mem::swap(&mut self.track_buffers, &mut s.track_buffers);
        std::mem::swap(&mut self.pre_fader_buffers, &mut s.pre_fader_buffers);
        std::mem::swap(&mut self.track_midi, &mut s.track_midi);
        std::mem::swap(&mut self.plan, &mut s.plan);
        std::mem::swap(&mut self.schedule, &mut s.schedule);
        std::mem::swap(&mut self.mix, &mut s.mix);
        std::mem::swap(&mut self.order, &mut s.order);
        std::mem::swap(&mut self.in_degree, &mut s.in_degree);
        std::mem::swap(&mut self.parent_index, &mut s.parent_index);
        std::mem::swap(&mut self.soloed_by_folder, &mut s.soloed_by_folder);
        std::mem::swap(&mut self.sc_readers, &mut s.sc_readers);
        std::mem::swap(&mut self.stage_generation, &mut s.generation);
        std::mem::swap(&mut self.streams, &mut s.streams);
        std::mem::swap(&mut self.ahead_stage, &mut s.ahead);
    }

    pub fn live(&self) -> &Arc<LiveShared> {
        &self.live
    }

    /// Size the live scratch: every input a block can have (the device's and the satellites'),
    /// and the master outputs past the device's. Allocates: message thread.
    pub(crate) fn prepare_live(&mut self) {
        let block = self.max_block.max(1);
        self.live_in = AudioBuffer::new(MAX_IO_CHANNELS, block);
        self.sat_out_buf = AudioBuffer::new(MAX_IO_CHANNELS, block);
        self.silent = vec![0.0; block];
        let width = self.mix.num_channels().max(MIN_TRACK_CHANNELS as usize);
        self.declicker.prepare(self.sample_rate, width);
        self.preview.prepare(block);
    }

    /// The device's inputs for this block, copied in by the callback.
    pub(crate) fn live_input_mut(&mut self) -> &mut AudioBuffer {
        &mut self.live_in
    }

    /// One live block of `n` samples from the inputs in `live_input_mut`: the count-in, the
    /// capture, the shared render with the monitored inputs, then the de-clicker and the monitor
    /// section. The result is in `mix()`.
    pub(crate) fn render_live(&mut self, n: usize) {
        let n = n.min(self.max_block);
        let transport = Arc::clone(&self.transport);
        let live = Arc::clone(&self.live);

        // Every MIDI queue into its block ONCE, before any track: per track, the second track
        // wanting a source would find it drained.
        self.midi_sources
            .collect(self.block_host_ns, n, self.sample_rate);

        // The count-in reaches the record point: recording starts here.
        if live.is_counting_in()
            && transport.position() >= live.record_start_target.load(Ordering::Acquire)
        {
            transport.record();
            live.set_counting_in(false);
        }

        let inputs = std::mem::take(&mut self.live_in);
        let mut views: [&[f32]; MAX_IO_CHANNELS] = [&[]; MAX_IO_CHANNELS];
        let n_in = self.live_in_count.min(inputs.num_channels());
        for (c, v) in views.iter_mut().enumerate().take(n_in) {
            *v = &inputs.channel(c)[..n];
        }
        let ins = &views[..n_in];

        // The whole block while recording OR counting in, with no punch gating: the pre-roll, the
        // lead-in, the punch region and the latency tail all reach the file, and the clip's window
        // is carved from it afterwards.
        if transport.is_recording() || live.is_counting_in() {
            self.capture(ins, n, transport.position());
        }

        let start = transport.position();
        let playing = transport.is_playing();
        self.render_block(n, None, ins);
        self.live_in = inputs;

        // Everything above is transport-driven, and the transport does not always move by exactly
        // one block. Before the preview (which is not the transport's to fade), never offline.
        self.declicker.process(&mut self.mix, start, playing, n);
        self.preview.render(&mut self.mix, n);

        // The monitor section, after the meters so they show the program level.
        if live.is_mono() && self.mix.num_channels() >= 2 {
            let (l, r) = self.mix.channels_mut().split_at_mut(1);
            for (a, b) in l[0][..n].iter_mut().zip(&mut r[0][..n]) {
                let m = 0.5 * (*a + *b);
                (*a, *b) = (m, m);
            }
        }
        if live.is_dim() {
            for ch in 0..self.mix.num_channels() {
                self.mix.channel_mut(ch)[..n]
                    .iter_mut()
                    .for_each(|s| *s *= 0.1);
            }
        }
    }

    /// Each take records its track's input channels: channel k of the take is channel k of the
    /// track's bus (or the device's own k-th without one); one the device does not have records
    /// silence, so the channels after it keep their places.
    fn capture(&mut self, ins: &[&[f32]], n: usize, pos: SampleCount) {
        let Some(set) = self.recordings.as_deref_mut() else {
            return;
        };
        if set.recs.is_empty() || n > self.silent.len() {
            return;
        }
        // Anchored on the first block actually written, so a skipped block never mis-anchors.
        let _ =
            self.live
                .capture_anchor
                .compare_exchange(-1, pos, Ordering::AcqRel, Ordering::Acquire);
        let silent = &self.silent[..n];
        for rec in &mut set.recs {
            let Some(input) = rec.input.as_mut() else {
                continue; // a MIDI take: nothing on the input channels
            };
            let ch = input.channels();
            let mut chans: [&[f32]; MAX_TRACK_CHANNELS as usize] =
                [silent; MAX_TRACK_CHANNELS as usize];
            for (k, c) in chans.iter_mut().enumerate().take(ch) {
                let src = rec.params.input_source_for(k as i32);
                if src >= 0 && (src as usize) < ins.len() {
                    *c = &ins[src as usize][..n];
                }
            }
            input.write(&chans[..ch], n);
        }
    }
}

/// A monitored track's input on its channels as it is recorded: a bus's channel k on the track's
/// channel k; a mono bus (and the default on a one-input device) on both sides of the first pair;
/// the default otherwise the device's first two on 1/2.
pub(crate) fn add_input(buf: &mut AudioBuffer, p: &TrackParams, inputs: &[&[f32]], n: usize) {
    let total = inputs.len();
    let mut add = |dst: usize, src: i32| {
        if dst < buf.num_channels() && src >= 0 && (src as usize) < total {
            let s = &inputs[src as usize][..n];
            for (d, v) in buf.channel_mut(dst)[..n].iter_mut().zip(s) {
                *d += *v;
            }
        }
    };
    let count = p.input_count();
    if count == 1 || (count == 0 && total == 1) {
        add(0, p.input_source_for(0));
        add(1, p.input_source_for(0));
    } else {
        let k = if count > 0 { count } else { 2 };
        for c in 0..k {
            add(c as usize, p.input_source_for(c));
        }
    }
}
