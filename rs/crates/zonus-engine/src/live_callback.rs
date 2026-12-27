//! The engine on a device (the C++ `AudioEngine` as an `AudioIODeviceCallback`): `EngineCallback`
//! is what a `zonus-io-api` stream calls, and `EngineHandle` is the message thread's side of it.
//!
//! The two talk through two rings. Commands go in (a new `Stage`, a recording pass to capture, its
//! end) and are applied at block start; what the audio thread lets go of comes back on the other
//! ring and is dropped by the handle, never on the audio thread. A command that would give
//! something back waits while the return ring is full. The callback marks its thread real-time for
//! the length of every block (`rt_guard`).
//!
//! The engine outlives its stream: what a stream calls is a thin `EngineCallback` over a slot the
//! handle shares, so the handle can mint another for a new stream -- another device, buffer size or
//! rate -- with the project, its devices and the transport kept (`EngineHandle::reopen`).

use std::cell::{Cell, UnsafeCell};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, AtomicUsize, Ordering};

use zonus_io_api::{ActiveConfig, AudioCallback, ProcessContext};
use zonus_media::source::AudioSourcePtr;

use crate::device_pool::{DevicePool, SatelliteInputs, SatelliteOutputs};
use crate::engine::{Engine, EngineSettings};
use crate::latency_calibrator::LatencyCalibrator;
use crate::live::{LiveShared, RecordingSet, Stage};
use crate::live_bridge::CalibrationRun;
use crate::metronome::MetronomeSettings;
use crate::midi_input::MidiSourceRx;
use crate::midi_output_bus::MidiOutSender;
use crate::preview::PreviewShared;
use crate::rt_guard::RtScope;
use crate::track::Track;
use crate::transport::Transport;

const RING: usize = 64;

thread_local! {
    /// Whether this thread has made its first arc-swap load (see `process`).
    static WARM: Cell<bool> = const { Cell::new(false) };
}

/// Applied by the audio thread at block start.
pub enum Command {
    Stage(Box<Stage>),
    SatelliteInputs(Box<SatelliteInputs>),
    SatelliteOutputs(Box<SatelliteOutputs>),
    Calibrate(Box<CalibrationRun>),
    /// Stop measuring: the run comes back, and the handle drops it.
    CancelCalibration,
    /// A source's queue into its slot.
    MidiSource(usize, Box<MidiSourceRx>),
    MidiOut(Box<MidiOutSender>),
    StartRecording(Box<RecordingSet>),
    StopRecording,
    /// Audition this source from its start; None stops and lets go of it.
    Preview(Option<AudioSourcePtr>),
    /// Every track's DSP and FX tails back to silence and the output de-clicker reset (the
    /// panic's audio-thread half, `EngineHandle::panic`).
    ResetState,
    /// Comp group `.0`'s lanes soloed by the mask `.1` (`EngineHandle::toggle_lane_solo`).
    LaneSolo(zonus_box::Uuid, u64),
    /// The threads beside the callback's that render the tracks; none renders them all on it
    /// (`EngineHandle::set_render_threads`).
    Workers(Option<Box<crate::worker_pool::WorkerPool>>),
    /// While true no device is processed and the output is silence; the callback acknowledges a
    /// pause (`Retired::DevicesPaused`) before it renders again, so the message thread may then
    /// reactivate the devices (a panic, `EngineHandle::panic`).
    PauseDevices(bool, u64),
    /// The render-ahead side from now on; none renders every track in the callback
    /// (`EngineHandle::set_anticipation`).
    Anticipation(Option<Box<crate::ahead_runner::AheadRunner>>),
}

/// Let go of by the audio thread, dropped by the handle.
pub enum Retired {
    /// Replaced, or refused because it was built for another rate or block size.
    Stage(Box<Stage>),
    Recording(Box<RecordingSet>),
    Source(AudioSourcePtr),
    SatelliteInputs(Box<SatelliteInputs>),
    SatelliteOutputs(Box<SatelliteOutputs>),
    Calibration(Box<CalibrationRun>),
    MidiSource(Box<MidiSourceRx>),
    MidiOut(Box<MidiOutSender>),
    /// Joined on the message thread: its threads are stopped there.
    Workers(Box<crate::worker_pool::WorkerPool>),
    /// The callback processes no device from now until told otherwise: the pause numbered so.
    DevicesPaused(u64),
    /// Stopped and joined on the message thread.
    Anticipation(Box<crate::ahead_runner::AheadRunner>),
}

/// What the stream was last prepared with, for the message thread.
#[derive(Debug, Default)]
pub struct StreamShape {
    rate_bits: AtomicU64,
    max_frames: AtomicUsize,
    inputs: AtomicUsize,
    outputs: AtomicUsize,
    input_latency: AtomicU32,
    output_latency: AtomicU32,
    prepares: AtomicU64,
    refused_stages: AtomicU64,
    cpu: crate::cpu_load::CpuLoad,
}

impl StreamShape {
    pub fn sample_rate(&self) -> f64 {
        f64::from_bits(self.rate_bits.load(Ordering::Acquire))
    }
    pub fn max_frames(&self) -> usize {
        self.max_frames.load(Ordering::Acquire)
    }
    pub fn inputs(&self) -> usize {
        self.inputs.load(Ordering::Acquire)
    }
    pub fn outputs(&self) -> usize {
        self.outputs.load(Ordering::Acquire)
    }
    /// The driver's figures, in frames.
    pub fn input_latency(&self) -> u32 {
        self.input_latency.load(Ordering::Acquire)
    }
    pub fn output_latency(&self) -> u32 {
        self.output_latency.load(Ordering::Acquire)
    }
    /// How many times the stream prepared the engine (each configuration change is one more).
    pub fn prepares(&self) -> u64 {
        self.prepares.load(Ordering::Acquire)
    }
    /// Stages that arrived built for another rate or block size than the stream's.
    pub fn refused_stages(&self) -> u64 {
        self.refused_stages.load(Ordering::Acquire)
    }
    /// The audio callback's share of its blocks' time, 0..1, smoothed (`CpuLoad`).
    pub fn cpu_load(&self) -> f32 {
        self.cpu.load()
    }
}

/// The audio thread's side: the engine and its rings, called by whichever stream holds the
/// slot's current `EngineCallback`.
struct CallbackCore {
    engine: Engine,
    commands: rtrb::Consumer<Command>,
    retired: rtrb::Producer<Retired>,
    shape: Arc<StreamShape>,
}

/// The core, and who may call it.
pub(crate) struct CallbackSlot {
    core: UnsafeCell<CallbackCore>,
    /// The `EngineCallback` in charge; an older one is let go and calls nothing.
    pub(crate) current: AtomicU64,
    /// Held for the length of a call: `process` only tries it, `prepare` (never real time) waits.
    busy: AtomicBool,
}

// SAFETY: the core is reached only in `CallbackSlot::with`, for the length of one call, while
// `busy` is held -- so two streams (an old one stopping, a new one starting) never touch it at once.
unsafe impl Sync for CallbackSlot {}

impl CallbackSlot {
    /// `f` on the core, when `id` is the callback in charge and no other call runs. `wait` waits
    /// for one that does (not on the audio thread); otherwise the call is skipped.
    fn with<R>(&self, id: u64, wait: bool, f: impl FnOnce(&mut CallbackCore) -> R) -> Option<R> {
        if self.current.load(Ordering::Acquire) != id {
            return None;
        }
        while self
            .busy
            .compare_exchange(false, true, Ordering::Acquire, Ordering::Relaxed)
            .is_err()
        {
            if !wait {
                return None;
            }
            std::thread::yield_now();
        }
        let r = (self.current.load(Ordering::Acquire) == id)
            // SAFETY: `busy` is held (see `Sync` above).
            .then(|| f(unsafe { &mut *self.core.get() }));
        self.busy.store(false, Ordering::Release);
        r
    }
}

/// What a stream calls: the engine through the shared slot. Only the newest one the handle made
/// (`split`, then `EngineHandle::stream_callback`) reaches it; an older one outputs silence.
pub struct EngineCallback {
    slot: Arc<CallbackSlot>,
    id: u64,
}

impl EngineCallback {
    pub(crate) fn new(slot: Arc<CallbackSlot>, id: u64) -> Self {
        Self { slot, id }
    }
}

/// Splits a built engine into the callback a stream owns and the handle the message thread keeps.
pub fn split(engine: Engine) -> (EngineCallback, EngineHandle) {
    engine
        .live()
        .perf()
        .publish_layout(crate::perf::PerfLayout::of(engine.tracks()));
    let (cmd_tx, cmd_rx) = rtrb::RingBuffer::new(RING);
    let (ret_tx, ret_rx) = rtrb::RingBuffer::new(RING);
    let shape = Arc::new(StreamShape::default());
    let mut handle = EngineHandle {
        commands: cmd_tx,
        retired: ret_rx,
        shape: Arc::clone(&shape),
        transport: Arc::clone(engine.transport()),
        settings: Arc::clone(engine.settings()),
        metronome: engine.metronome_settings(),
        live: Arc::clone(engine.live()),
        preview: Arc::clone(engine.preview.shared()),
        tracks: crate::live_record::track_infos(engine.tracks()),
        recording: crate::live_record::RecordingState::default(),
        pool: DevicePool::default(),
        calibrator: None,
        calibration_returned: None,
        calibration_id: None,
        next_calibration_id: 0,
        midi: crate::live_midi::MidiState::default(),
        stream_media: None,
        stream_uses: Vec::new(),
        device_factory: None,
        device_sets: Default::default(),
        next_generation: 1,
        stretches: Default::default(),
        automation: Default::default(),
        media_kept: Default::default(),
        slot: None,
        lane_solos: Default::default(),
        render_threads: 1,
        anticipation_ms: 0,
        paused_ack: None,
        next_pause: 1,
        pending_device_restarts: Default::default(),
        stage_memory: (0, 0, 0),
        preview_read_ahead: None,
    };
    let slot = Arc::new(CallbackSlot {
        core: UnsafeCell::new(CallbackCore {
            engine,
            commands: cmd_rx,
            retired: ret_tx,
            shape,
        }),
        current: AtomicU64::new(1),
        busy: AtomicBool::new(false),
    });
    let cb = EngineCallback {
        slot: Arc::clone(&slot),
        id: 1,
    };
    handle.slot = Some(slot);
    (cb, handle)
}

impl AudioCallback for EngineCallback {
    fn prepare(&mut self, config: &ActiveConfig) {
        self.slot.with(self.id, true, |c| c.prepare(config));
    }

    fn process(&mut self, ctx: &mut ProcessContext<'_>) {
        if self.slot.with(self.id, false, |c| c.process(ctx)).is_none() {
            ctx.clear_outputs(); // replaced, or the slot is busy for the instant of a re-home
        }
    }
}

impl CallbackCore {
    fn apply_commands(&mut self) {
        while !self.retired.is_full() {
            let Ok(cmd) = self.commands.pop() else {
                return;
            };
            let back = match cmd {
                Command::Stage(mut s) => {
                    let e = &mut self.engine;
                    if s.sample_rate == e.sample_rate && s.max_block == e.max_block {
                        // The new tracks share processors with the old: none of the old may still
                        // be rendering ahead, and the render-ahead side must be out of their stage.
                        e.reclaim_ahead();
                        e.swap_stage(&mut s);
                        e.publish_ahead_stage();
                    } else {
                        self.shape.refused_stages.fetch_add(1, Ordering::AcqRel);
                    }
                    Some(Retired::Stage(s))
                }
                Command::StartRecording(set) => {
                    self.engine.recordings.replace(set).map(Retired::Recording)
                }
                Command::StopRecording => self.engine.recordings.take().map(Retired::Recording),
                Command::Preview(src) => self.engine.preview.play(src).map(Retired::Source),
                Command::SatelliteInputs(s) => {
                    self.engine.sat_in.replace(s).map(Retired::SatelliteInputs)
                }
                Command::SatelliteOutputs(s) => self
                    .engine
                    .sat_out
                    .replace(s)
                    .map(Retired::SatelliteOutputs),
                Command::Calibrate(run) => self
                    .engine
                    .calibration
                    .replace(run)
                    .map(Retired::Calibration),
                Command::CancelCalibration => {
                    self.engine.calibration.take().map(Retired::Calibration)
                }
                Command::MidiSource(slot, rx) => self
                    .engine
                    .midi_sources
                    .install(slot, rx)
                    .map(Retired::MidiSource),
                Command::MidiOut(tx) => self.engine.midi_out.replace(tx).map(Retired::MidiOut),
                Command::Workers(pool) => {
                    std::mem::replace(&mut self.engine.pool, pool).map(Retired::Workers)
                }
                Command::PauseDevices(on, id) => {
                    // The message thread reactivates the devices next: none may be running ahead.
                    self.engine.reclaim_ahead();
                    self.engine.devices_paused = on;
                    on.then_some(Retired::DevicesPaused(id))
                }
                Command::ResetState => {
                    self.engine.reclaim_ahead();
                    self.engine.reset_engine_state();
                    self.engine.declicker.reset();
                    None
                }
                Command::LaneSolo(comp, mask) => {
                    self.engine.reclaim_ahead();
                    crate::live_lane_solo::apply_one(&mut self.engine.tracks, comp, mask);
                    None
                }
                Command::Anticipation(runner) => {
                    let e = &mut self.engine;
                    e.reclaim_ahead();
                    if let Some(old) = e.ahead.as_deref() {
                        old.shared().replace_stage(None);
                    }
                    let old = std::mem::replace(&mut e.ahead, runner);
                    e.publish_ahead_stage();
                    old.map(Retired::Anticipation)
                }
            };
            if let Some(b) = back {
                // Room was checked above, and only this thread pushes.
                let _ = self.retired.push(b);
            }
        }
    }
}

impl CallbackCore {
    fn prepare(&mut self, config: &ActiveConfig) {
        let rate = f64::from(config.sample_rate);
        let block = config.max_frames as usize;
        self.shape.cpu.reset();
        self.engine.prepare(rate, block);
        self.engine.prepare_live();
        let s = &self.shape;
        s.rate_bits.store(rate.to_bits(), Ordering::Release);
        s.max_frames.store(block, Ordering::Release);
        s.inputs
            .store(config.input_channels.len(), Ordering::Release);
        s.outputs
            .store(config.output_channels.len(), Ordering::Release);
        s.input_latency
            .store(config.latency.input_frames, Ordering::Release);
        s.output_latency
            .store(config.latency.output_frames, Ordering::Release);
        s.prepares.fetch_add(1, Ordering::AcqRel);
        self.engine.output_latency_ns =
            (f64::from(config.latency.output_frames) * 1.0e9 / rate.max(1.0)) as u64;
    }

    /// One block, timed for the CPU read-out.
    fn process(&mut self, ctx: &mut ProcessContext<'_>) {
        let t0 = std::time::Instant::now();
        self.process_block(ctx);
        let took = t0.elapsed();
        let rate = self.shape.sample_rate();
        self.shape
            .cpu
            .register(took.as_secs_f64(), ctx.frames(), rate);
        // The block against its deadline, for the performance panel.
        let perf = self.engine.live().perf();
        perf.block.add(crate::perf::ns(took));
        perf.deadline_ns.store(
            (ctx.frames() as f64 * 1.0e9 / rate.max(1.0)) as u64,
            std::sync::atomic::Ordering::Relaxed,
        );
    }

    fn process_block(&mut self, ctx: &mut ProcessContext<'_>) {
        // arc-swap gives every thread a debt slot on its first load, and that first load allocates
        // (once per thread, ever). Made here, before the thread is marked real-time, so the one
        // allocation is the stream's start and never a block's.
        if !WARM.with(Cell::get) {
            drop(self.engine.transport().tempo_map());
            WARM.with(|w| w.set(true));
        }
        let _rt = RtScope::enter();
        self.apply_commands();
        self.engine.block_host_ns = ctx.host_time_ns;
        if ctx.xrun {
            self.engine.live().note_xrun();
        }
        let n = ctx.frames().min(self.engine.max_block());
        let primary = {
            let ins = self.engine.live_input_mut();
            let count = ins.num_channels().min(ctx.input_count());
            for c in 0..count {
                ins.channel_mut(c)[..n].copy_from_slice(&ctx.input(c)[..n]);
            }
            count
        };
        self.engine
            .live()
            .input_meter()
            .measure(&self.engine.live_in.channels()[..primary], n);
        self.engine.pull_satellites(primary, n);
        // A measurement replaces the render: the chirp out, the capture in, the transport still.
        if let (true, finished) = self.engine.calibrate(ctx, n) {
            if let Some(run) = finished {
                // Room was left by apply_commands only for commands; a full ring keeps the run
                // until the next block rather than drop it here.
                if let Err(rtrb::PushError::Full(Retired::Calibration(run))) =
                    self.retired.push(Retired::Calibration(run))
                {
                    self.engine.calibration = Some(run);
                }
            }
            return;
        }
        if self.engine.devices_paused {
            // Devices are being reactivated on the message thread.
            self.engine.mix.clear_range(0, n);
        } else {
            self.engine.render_live(n);
        }
        route_master(&mut self.engine, ctx, n);
        self.engine.push_satellites(n);
    }
}

/// The master mix onto the master bus's outputs: channel k to the bus's k-th, as many as both have;
/// a one-output bus takes the first pair summed. The output space is the device's channels, then
/// the satellites' (`sat_out_buf`). Untargeted outputs stay silent.
fn route_master(engine: &mut Engine, ctx: &mut ProcessContext<'_>, n: usize) {
    ctx.clear_outputs();
    let sat_channels = engine.sat_out.as_ref().map_or(0, |s| s.channels());
    if sat_channels > 0 {
        engine.sat_out_buf.clear_range(0, n);
    }
    let (mix, live, sat) = (&engine.mix, &engine.live, &mut engine.sat_out_buf);
    let outs = ctx.output_count();
    let count = live.master_output_count();
    let width = mix.num_channels();
    let routes = match count {
        0 => width.min(outs),
        1 => width.min(2),
        c => c.min(width),
    };
    for k in 0..routes {
        let dest = match count {
            0 => k as i32,
            1 => live.master_output(0),
            _ => live.master_output(k),
        };
        if dest < 0 {
            continue;
        }
        let dest = dest as usize;
        let out = if dest < outs {
            ctx.output(dest)
        } else if dest - outs < sat_channels.min(sat.num_channels()) {
            sat.channel_mut(dest - outs)
        } else {
            continue;
        };
        for (o, s) in out[..n].iter_mut().zip(&mix.channel(k)[..n]) {
            *o += *s;
        }
    }
    // The hardware sends and a click on its own bus: into the same combined-output space, on top
    // of the master (C++ adds `hwOutBuf` the same way).
    if engine.hw_used {
        let (hw, sat) = (&engine.hw_out, &mut engine.sat_out_buf);
        for c in 0..hw.num_channels() {
            let out = if c < outs {
                ctx.output(c)
            } else if c - outs < sat_channels.min(sat.num_channels()) {
                sat.channel_mut(c - outs)
            } else {
                break;
            };
            for (o, s) in out[..n].iter_mut().zip(&hw.channel(c)[..n]) {
                *o += *s;
            }
        }
    }
}

/// The message thread's side.
pub struct EngineHandle {
    pub(crate) commands: rtrb::Producer<Command>,
    pub(crate) retired: rtrb::Consumer<Retired>,
    pub(crate) shape: Arc<StreamShape>,
    pub(crate) transport: Arc<Transport>,
    pub(crate) settings: Arc<EngineSettings>,
    pub(crate) metronome: Arc<MetronomeSettings>,
    pub(crate) live: Arc<LiveShared>,
    pub(crate) preview: Arc<PreviewShared>,
    pub(crate) tracks: Vec<crate::live_record::TrackInfo>,
    pub(crate) recording: crate::live_record::RecordingState,
    pub(crate) pool: DevicePool,
    pub(crate) calibrator: Option<LatencyCalibrator>,
    pub(crate) calibration_returned: Option<Box<CalibrationRun>>,
    /// The run `calibrator` waits for, and the last id given: a run with another id (cancelled,
    /// or replaced) is dropped when it comes back.
    pub(crate) calibration_id: Option<u64>,
    pub(crate) next_calibration_id: u64,
    pub(crate) midi: crate::live_midi::MidiState,
    pub(crate) stream_media: Option<crate::runtime_clips::StreamMedia>,
    /// Which clips read which streamed sources, from the last build.
    pub(crate) stream_uses: Vec<crate::runtime_clips::StreamUse>,
    /// What `rebuild` makes devices with; none builds every device as a stand-in.
    pub(crate) device_factory: Option<Box<dyn zonus_plugin_api::devices::DeviceFactory>>,
    /// The devices of every set of tracks handed over and not yet back, by stage generation: an
    /// instance is dropped only once the tracks running its processor have returned.
    pub(crate) device_sets: crate::runtime_devices::DeviceSets,
    pub(crate) next_generation: u64,
    pub(crate) stretches: crate::live_stretch::LiveStretches,
    pub(crate) automation: crate::live_automation::LiveAutomation,
    /// The media the last build opened, for the next (`MediaKept`).
    pub(crate) media_kept: crate::runtime_clips::MediaKept,
    /// The callback core every stream reaches the engine through (always set by `split`).
    pub(crate) slot: Option<Arc<CallbackSlot>>,
    /// Each comp group's soloed lanes (transient: never saved, kept across rebuilds).
    pub(crate) lane_solos: std::collections::BTreeMap<zonus_box::Uuid, u64>,
    /// The read-ahead a previewed file streams through when media does not stream.
    pub(crate) preview_read_ahead: Option<Arc<zonus_media::source::ReadAhead>>,
    /// How many threads render the tracks, the callback's included (`set_render_threads`).
    /// What the last stage handed over holds (`live_perf::stage_bytes`).
    pub(crate) stage_memory: (u64, usize, u64),
    /// The pause the callback last acknowledged (`collect`), and the next one's number: a late
    /// acknowledgement of an earlier pause is not taken for this one's.
    pub(crate) paused_ack: Option<u64>,
    pub(crate) next_pause: u64,
    pub(crate) pending_device_restarts: std::collections::BTreeSet<zonus_box::Uuid>,
    pub(crate) render_threads: usize,
    /// How far ahead the chains that can be are rendered, in ms; 0 off (`set_anticipation`).
    pub(crate) anticipation_ms: u32,
}

impl EngineHandle {
    pub fn transport(&self) -> &Arc<Transport> {
        &self.transport
    }
    pub fn settings(&self) -> &Arc<EngineSettings> {
        &self.settings
    }
    pub fn metronome_settings(&self) -> &Arc<MetronomeSettings> {
        &self.metronome
    }
    pub fn live(&self) -> &Arc<LiveShared> {
        &self.live
    }
    pub fn shape(&self) -> &Arc<StreamShape> {
        &self.shape
    }
    /// The audio callback's CPU load, 0..1, smoothed (C++ `AudioDeviceManager::getCpuUsage`).
    /// Any thread, no lock.
    pub fn cpu_load(&self) -> f32 {
        self.shape.cpu_load()
    }
    /// The audition's play state and position.
    pub fn preview_state(&self) -> &Arc<PreviewShared> {
        &self.preview
    }

    /// Audition `source` (at the engine's rate) from its start, monitor only; None stops it.
    pub fn preview(&mut self, source: Option<AudioSourcePtr>) -> Result<(), String> {
        self.preview
            .sending(source.as_ref().map_or(0, |s| s.len() as i64));
        let sent = self.send(Command::Preview(source));
        if sent.is_err() {
            self.preview.not_sent();
        }
        sent
    }

    /// Hand the audio thread a new set of tracks, prepared at the stream's rate and block size.
    /// The old set comes back and is dropped by `collect`. Allocates: message thread.
    pub fn set_tracks(&mut self, tracks: Vec<Track>) -> Result<(), String> {
        self.set_tracks_with_devices(tracks, crate::runtime_devices::DeviceSet::default())
    }

    /// [`set_tracks`](Self::set_tracks) with the devices whose processors the tracks run: the
    /// handle keeps them until those tracks come back from the audio thread.
    pub fn set_tracks_with_devices(
        &mut self,
        mut tracks: Vec<Track>,
        mut devices: crate::runtime_devices::DeviceSet,
    ) -> Result<(), String> {
        crate::live_lane_solo::apply_all(&self.lane_solos, &mut tracks);
        let infos = crate::live_record::track_infos(&tracks);
        let rate = self.shape.sample_rate();
        let mut stage = Stage::new(tracks, rate, self.shape.max_frames());
        let lookahead =
            (f64::from(self.anticipation_ms) * rate / 1000.0) as crate::types::SampleCount;
        if lookahead > 0 {
            stage.anticipate(lookahead);
        }
        self.stage_memory = crate::live_perf::stage_bytes(&stage);
        // Who the performance panel measures: these tracks and their devices.
        self.live
            .perf()
            .publish_layout(crate::perf::PerfLayout::of(&stage.tracks));
        let generation = self.next_generation;
        stage.generation = generation;
        stage.streams = self.stream_uses.clone();
        devices.set_generation(generation);
        // Kept before sending: a refused stage comes back with this generation too.
        self.device_sets.borrow_mut().push((generation, devices));
        if let Err(e) = self.send(Command::Stage(Box::new(stage))) {
            // Not sent: the stage (and its processors) is already gone with the error.
            self.device_sets.borrow_mut().pop();
            return Err(e);
        }
        self.next_generation += 1;
        self.tracks = infos;
        self.resolve_midi_routing();
        Ok(())
    }

    /// What `rebuild` makes the devices with from now on (None: every device a stand-in).
    pub fn set_device_factory(
        &mut self,
        factory: Option<Box<dyn zonus_plugin_api::devices::DeviceFactory>>,
    ) {
        self.device_factory = factory;
    }

    /// The devices of the tracks handed over last; none before the first handover (or while the
    /// project's [`running_devices`](Self::running_devices) is being asked). A rebuild keeps every
    /// instance whose box still names it (`RuntimeDevice::made_in` stays); the previous set's other
    /// instances live until their tracks come back from the audio thread (`collect`), and an editor
    /// still open in one is closed when it goes. Hold the borrow briefly.
    pub fn devices_mut(
        &mut self,
    ) -> Option<std::cell::RefMut<'_, crate::runtime_devices::DeviceSet>> {
        let sets = self.device_sets.try_borrow_mut().ok()?;
        std::cell::RefMut::filter_map(sets, |v| v.last_mut().map(|(_, d)| d)).ok()
    }

    /// The playing devices as the model asks about them (`DeviceRuntime`), for
    /// `Project::set_device_runtime`.
    pub fn running_devices(&self) -> crate::device_adapters::RunningDevices {
        crate::device_adapters::RunningDevices::new(self.device_sets.clone())
    }

    /// How many sets of devices are held: the playing one, and any whose tracks have not come
    /// back yet.
    pub fn device_generations(&self) -> usize {
        self.device_sets.borrow().len()
    }

    pub(crate) fn send(&mut self, cmd: Command) -> Result<(), String> {
        self.commands
            .push(cmd)
            .map_err(|_| "The audio engine is not taking changes (its queue is full).".into())
    }

    /// Drop what the audio thread let go of; a recording pass that came back is kept for
    /// `finish_recording`.
    pub fn collect(&mut self) {
        while let Ok(r) = self.retired.pop() {
            match r {
                Retired::Stage(s) => {
                    // The tracks first: their processors belong to the set's instances.
                    let generation = s.generation;
                    drop(s);
                    let mut sets = self.device_sets.borrow_mut();
                    if let Some(i) = sets.iter().position(|(g, _)| *g == generation) {
                        sets.remove(i);
                    }
                }
                Retired::Recording(set) => self.recording.returned = Some(set),
                Retired::Source(s) => drop(s),
                Retired::SatelliteInputs(s) => drop(s),
                Retired::SatelliteOutputs(s) => drop(s),
                Retired::Calibration(run) => {
                    if Some(run.id) == self.calibration_id {
                        self.calibration_returned = Some(run);
                    }
                }
                Retired::MidiSource(q) => drop(q),
                Retired::MidiOut(tx) => drop(tx),
                Retired::Workers(pool) => drop(pool),
                Retired::DevicesPaused(id) => self.paused_ack = Some(id),
                Retired::Anticipation(runner) => drop(runner),
            }
        }
    }
}

impl Drop for EngineHandle {
    /// Devices whose tracks may still be on the audio thread are leaked rather than destroyed: a
    /// plugin destroyed under a live processor is a crash, and a handle goes away with the engine.
    fn drop(&mut self) {
        self.collect();
        for (_, set) in self.device_sets.borrow_mut().drain(..) {
            std::mem::forget(set);
        }
    }
}
