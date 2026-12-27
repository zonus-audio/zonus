//! The engine's render side (the C++ `AudioEngine`'s state and `renderBlock`'s scratch): the
//! tracks, the transport, the metronome, and every buffer a block needs, sized in `prepare` so a
//! block allocates nothing. The block itself is `engine_render.rs`; the routing helpers
//! `engine_routing.rs`.
//!
//! The engine owns its tracks and renders through `&mut`, so nothing here snapshots a send list
//! under a lock the way C++ did: the message thread's live edits arrive as parameter atomics, and
//! structural edits replace the tracks (the real-time handover comes with step 3).

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicI32, Ordering};

use zonus_plugin_api::EventList;

use crate::buffer::AudioBuffer;
use crate::declicker::OutputDeclicker;
use crate::fx_graph::EVENT_CAPACITY;
use crate::live::{LiveShared, RecordingSet, Stage};
use crate::metronome::{Metronome, MetronomeSettings, PulseList};
use crate::pan_law::PanLaw;
use crate::track::Track;
use crate::transport::Transport;
use crate::types::MIN_TRACK_CHANNELS;

/// Where an offline render reads in the existing mixer.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RenderSource {
    Master,
    Freeze(usize),
    Track(usize),
    Stem(usize),
}

#[derive(Debug)]
pub struct RenderTap {
    pub source: RenderSource,
    pub dest: AudioBuffer,
    pub captured: bool,
}

/// What the message thread sets on the engine as a whole.
#[derive(Debug)]
pub struct EngineSettings {
    pan_law: AtomicI32,
    /// Whether the chains keep running when stopped, so tails ring out.
    fx_tails: AtomicBool,
}

impl Default for EngineSettings {
    /// Tails ring out after a stop until told otherwise, as C++ `AudioEngine::fxTails { true }`.
    fn default() -> Self {
        Self {
            pan_law: AtomicI32::new(0),
            fx_tails: AtomicBool::new(true),
        }
    }
}

impl EngineSettings {
    pub fn set_pan_law(&self, law: PanLaw) {
        self.pan_law.store(law as i32, Ordering::Relaxed);
    }
    pub fn pan_law(&self) -> PanLaw {
        PanLaw::from_i32(self.pan_law.load(Ordering::Relaxed))
    }
    pub fn set_fx_tails(&self, on: bool) {
        self.fx_tails.store(on, Ordering::Relaxed);
    }
    pub fn fx_tails(&self) -> bool {
        self.fx_tails.load(Ordering::Relaxed)
    }
}

pub struct Engine {
    pub(crate) transport: Arc<Transport>,
    pub(crate) settings: Arc<EngineSettings>,
    pub(crate) tracks: Vec<Track>,
    /// Which handed-over set of tracks plays (`Stage::generation`); 0 for tracks set directly.
    pub(crate) stage_generation: u64,
    /// Where the playing tracks' clips read streamed sources (`Stage::streams`), live only.
    pub(crate) streams: Vec<crate::runtime_clips::StreamUse>,
    pub(crate) metronome: Metronome,
    pub(crate) sample_rate: f64,
    pub(crate) max_block: usize,
    // Per block, sized in `prepare`.
    pub(crate) track_buffers: Vec<AudioBuffer>,
    /// Per track, its chain's output before the fader, for the taps and sends that read it there.
    pub(crate) pre_fader_buffers: Vec<AudioBuffer>,
    /// Per track, the MIDI it hears and then what its chain produced (MIDI OUT reads it).
    pub(crate) track_midi: Vec<EventList>,
    /// Who feeds whom this block, in the serial order (`block_plan.rs`).
    pub(crate) plan: crate::block_plan::BlockPlan,
    /// The plan's tasks handed to threads (`block_schedule.rs`).
    pub(crate) schedule: crate::block_schedule::BlockSchedule,
    /// The threads beside the caller's that render tracks; none renders them all on the caller's.
    pub(crate) pool: Option<Box<crate::worker_pool::WorkerPool>>,
    /// The render-ahead side (live only; `ahead_runner.rs`). Declared before the stage's part it
    /// reads, so it is stopped and joined before that is dropped.
    pub(crate) ahead: Option<Box<crate::ahead_runner::AheadRunner>>,
    /// The tracks of this stage that can be rendered ahead, their shells and rings
    /// (`anticipation.rs`).
    pub(crate) ahead_stage: Option<Box<crate::anticipation::AheadStage>>,
    /// A panic's reactivation is running on the message thread: no device is processed.
    pub(crate) devices_paused: bool,
    pub(crate) mix: AudioBuffer,
    pub(crate) midi: EventList,
    pub(crate) order: Vec<usize>,
    pub(crate) in_degree: Vec<usize>,
    pub(crate) parent_index: Vec<Option<usize>>,
    pub(crate) soloed_by_folder: Vec<bool>,
    /// Per source track: (reader track, feed slot).
    pub(crate) sc_readers: Vec<Vec<(usize, usize)>>,
    pub(crate) pulses: PulseList,
    // Transport edges, for MIDI.
    pub(crate) was_playing: bool,
    pub(crate) next_expected: i64,
    // Live only (`live.rs`): the shared live state, the takes being captured, the device's inputs
    // for this block, a block of silence, and the de-clicker.
    pub(crate) live: Arc<LiveShared>,
    pub(crate) recordings: Option<Box<RecordingSet>>,
    pub(crate) live_in: AudioBuffer,
    pub(crate) silent: Vec<f32>,
    pub(crate) declicker: OutputDeclicker,
    pub(crate) preview: crate::preview::PreviewPlayer,
    /// How many of `live_in`'s channels this block has: the device's, then the satellites'.
    pub(crate) live_in_count: usize,
    pub(crate) sat_in: Option<Box<crate::device_pool::SatelliteInputs>>,
    pub(crate) sat_out: Option<Box<crate::device_pool::SatelliteOutputs>>,
    /// Master output channels past the device's own, for the satellite outputs.
    pub(crate) sat_out_buf: AudioBuffer,
    pub(crate) calibration: Option<Box<crate::live_bridge::CalibrationRun>>,
    // MIDI (live only): the sources' queues and blocks, the output queue, and when this block's
    // first sample is heard (host nanoseconds), for what leaves for a hardware port.
    pub(crate) midi_sources: crate::midi_input::MidiSources,
    pub(crate) midi_out: Option<Box<crate::midi_output_bus::MidiOutSender>>,
    pub(crate) block_host_ns: u64,
    pub(crate) output_latency_ns: u64,
    /// The master output's BS.1770 meter, live only; its readings are `live.loudness()`. Boxed:
    /// its windows and histograms are some 13 KB.
    pub(crate) loudness: Box<zonus_dsp::LoudnessMeter>,
    /// The combined outputs (the device's, then the satellites') the hardware sends and a click on
    /// its own bus add into, live only; `hw_used` says this block wrote it (C++ `hwOutBuf`).
    pub(crate) hw_out: AudioBuffer,
    pub(crate) hw_used: bool,
    /// The click rendered alone, for its own output bus.
    pub(crate) click_buf: AudioBuffer,
}

/// The combined outputs a hardware send can name: the device's and the satellites'.
pub(crate) const HW_OUT_CHANNELS: usize = 2 * crate::live::MAX_IO_CHANNELS;

impl Engine {
    pub fn new(transport: Arc<Transport>) -> Self {
        let metronome = Metronome::new(Arc::new(MetronomeSettings::default()));
        let loudness = Box::new(zonus_dsp::LoudnessMeter::new());
        let live = Arc::new(LiveShared::with_loudness(Arc::clone(loudness.readings())));
        Self {
            transport,
            settings: Arc::new(EngineSettings::default()),
            tracks: Vec::new(),
            stage_generation: 0,
            streams: Vec::new(),
            metronome,
            sample_rate: 0.0,
            max_block: 0,
            track_buffers: Vec::new(),
            pre_fader_buffers: Vec::new(),
            track_midi: Vec::new(),
            plan: crate::block_plan::BlockPlan::default(),
            schedule: crate::block_schedule::BlockSchedule::default(),
            pool: None,
            ahead: None,
            ahead_stage: None,
            devices_paused: false,
            mix: AudioBuffer::default(),
            midi: EventList::with_capacity(EVENT_CAPACITY),
            order: Vec::new(),
            in_degree: Vec::new(),
            parent_index: Vec::new(),
            soloed_by_folder: Vec::new(),
            sc_readers: Vec::new(),
            pulses: PulseList::default(),
            was_playing: false,
            next_expected: 0,
            live,
            recordings: None,
            live_in: AudioBuffer::default(),
            silent: Vec::new(),
            declicker: OutputDeclicker::default(),
            preview: crate::preview::PreviewPlayer::default(),
            live_in_count: 0,
            sat_in: None,
            sat_out: None,
            sat_out_buf: AudioBuffer::default(),
            calibration: None,
            midi_sources: crate::midi_input::MidiSources::default(),
            midi_out: None,
            block_host_ns: 0,
            output_latency_ns: 0,
            loudness,
            hw_out: AudioBuffer::default(),
            hw_used: false,
            click_buf: AudioBuffer::default(),
        }
    }

    pub fn transport(&self) -> &Arc<Transport> {
        &self.transport
    }
    pub fn settings(&self) -> &Arc<EngineSettings> {
        &self.settings
    }
    pub fn metronome(&self) -> &Metronome {
        &self.metronome
    }
    pub fn metronome_settings(&self) -> Arc<MetronomeSettings> {
        Arc::clone(self.metronome.settings())
    }
    pub fn sample_rate(&self) -> f64 {
        self.sample_rate
    }
    pub fn max_block(&self) -> usize {
        self.max_block
    }

    pub fn tracks(&self) -> &[Track] {
        &self.tracks
    }
    pub fn tracks_mut(&mut self) -> &mut Vec<Track> {
        &mut self.tracks
    }
    /// Replace every track, prepared for the engine's rate and block. Message thread.
    pub fn set_tracks(&mut self, tracks: Vec<Track>) {
        self.tracks = tracks;
        self.size_buffers();
    }
    /// How many threads render a block's tracks: `n - 1` workers beside the caller's thread, each
    /// running `setup` first (the live engine's real-time setup); 1 renders them all on the
    /// caller's, as before. Spawns and joins: message thread, never while a block runs.
    pub fn set_render_threads(&mut self, n: usize, setup: Option<crate::worker_pool::WorkerSetup>) {
        self.pool = crate::worker_pool::WorkerPool::for_threads(n, setup);
    }

    /// How many blocks so far rendered their tracks on several threads.
    pub fn parallel_blocks(&self) -> u64 {
        self.live.parallel_blocks()
    }

    /// How many threads render a block's tracks, the caller's included.
    pub fn render_threads(&self) -> usize {
        1 + self
            .pool
            .as_deref()
            .map_or(0, crate::worker_pool::WorkerPool::workers)
    }

    pub fn master_index(&self) -> Option<usize> {
        self.tracks.iter().position(Track::is_master)
    }

    /// Size everything for `sample_rate` and blocks up to `max_block`, the tracks included.
    /// Allocates: message thread.
    pub fn prepare(&mut self, sample_rate: f64, max_block: usize) {
        self.sample_rate = sample_rate;
        self.max_block = max_block.max(1);
        self.transport.prepare(sample_rate);
        self.metronome.prepare(sample_rate);
        self.loudness.prepare(sample_rate);
        self.hw_out = AudioBuffer::new(HW_OUT_CHANNELS, self.max_block);
        self.click_buf = AudioBuffer::new(2, self.max_block);
        self.size_buffers();
    }

    /// The per-track buffers and the routing scratch, for the tracks as they are now: the same
    /// `Stage` a live engine is handed, built in place.
    pub(crate) fn size_buffers(&mut self) {
        // The real tracks back from the render-ahead side first; the new stage renders none ahead
        // until a build gives it the rings for its block size.
        self.reclaim_ahead();
        let tracks = std::mem::take(&mut self.tracks);
        let mut stage = Stage::new(tracks, self.sample_rate, self.max_block);
        self.swap_stage(&mut stage);
        self.publish_ahead_stage();
    }

    /// The master mix of the last block.
    pub fn mix(&self) -> &AudioBuffer {
        &self.mix
    }

    /// How many channels a render of `track_index` has: that track's, or the master's for the mix.
    pub fn width_of(&self, track_index: i32) -> usize {
        let t = if track_index >= 0 {
            self.tracks.get(track_index as usize)
        } else {
            self.master_index().map(|i| &self.tracks[i])
        };
        t.map_or(MIN_TRACK_CHANNELS, Track::num_channels) as usize
    }
}
