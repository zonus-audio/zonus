//! The session's clock and play state (the C++ `engine/Transport`).
//!
//! Written from the audio thread (`advance`) and the message thread (play, stop, locate): every
//! shared field is atomic. The tempo and meter maps are published as snapshots (`arc-swap`) that
//! the audio thread loads without a lock, where C++ took a try-lock and fell back to the nominal
//! tempo for a block when it missed. The publisher keeps the snapshot it replaced until the next
//! publish, so the audio thread does not drop the last reference to a map in the ordinary case;
//! the engine-wide collector comes with the engine snapshot.

use std::sync::Arc;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicI64, AtomicU8, AtomicU32, Ordering};

use arc_swap::ArcSwap;
use zonus_model::meter_map::MeterMap;
use zonus_model::tempo_map::TempoMap;

use crate::atomic::AtomicF64;
use crate::types::{MusicalTiming, SampleCount};

const FALLBACK_RATE: f64 = 44100.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum State {
    Stopped = 0,
    Playing = 1,
    Paused = 2,
    Recording = 3,
}

impl State {
    fn from_u8(v: u8) -> Self {
        match v {
            1 => Self::Playing,
            2 => Self::Paused,
            3 => Self::Recording,
            _ => Self::Stopped,
        }
    }
}

/// What `stop` does with the playhead: a user preference.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[repr(u8)]
pub enum PostStop {
    #[default]
    Stay = 0,
    ReturnToStart = 1,
    ReturnToOrigin = 2,
}

/// The map snapshots a publish replaced.
#[derive(Debug, Default)]
struct Retired {
    tempo: Option<Arc<TempoMap>>,
    meter: Option<Arc<MeterMap>>,
}

#[derive(Debug)]
pub struct Transport {
    state: AtomicU8,
    position: AtomicI64,
    post_stop: AtomicU8,
    /// Where play or record last started (for `ReturnToStart`).
    play_start: AtomicI64,
    /// The tempo at beat 0: the metronome's and count-in's nominal tempo.
    tempo_bpm: AtomicF64,
    sample_rate: AtomicF64,
    punch_enabled: AtomicBool,
    punch_in: AtomicI64,
    punch_out: AtomicI64,
    loop_enabled: AtomicBool,
    loop_start: AtomicI64,
    loop_end: AtomicI64,
    tempo: ArcSwap<TempoMap>,
    tempo_generation: AtomicU32,
    meter: ArcSwap<MeterMap>,
    /// The snapshots replaced last, kept alive one publish longer (see the module note).
    retired: Mutex<Retired>,
}

impl Default for Transport {
    fn default() -> Self {
        Self {
            state: AtomicU8::new(State::Stopped as u8),
            position: AtomicI64::new(0),
            post_stop: AtomicU8::new(PostStop::Stay as u8),
            play_start: AtomicI64::new(0),
            tempo_bpm: AtomicF64::new(120.0),
            sample_rate: AtomicF64::new(FALLBACK_RATE),
            punch_enabled: AtomicBool::new(false),
            punch_in: AtomicI64::new(0),
            punch_out: AtomicI64::new(0),
            loop_enabled: AtomicBool::new(false),
            loop_start: AtomicI64::new(0),
            loop_end: AtomicI64::new(0),
            tempo: ArcSwap::from_pointee(TempoMap::default()),
            tempo_generation: AtomicU32::new(0),
            meter: ArcSwap::from_pointee(MeterMap::default()),
            retired: Mutex::new(Retired::default()),
        }
    }
}

impl Transport {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn prepare(&self, sample_rate: f64) {
        self.sample_rate.store(if sample_rate > 0.0 {
            sample_rate
        } else {
            FALLBACK_RATE
        });
    }

    pub fn sample_rate(&self) -> f64 {
        self.sample_rate.load()
    }

    fn rate(&self) -> f64 {
        let sr = self.sample_rate.load();
        if sr > 0.0 { sr } else { FALLBACK_RATE }
    }

    pub fn state(&self) -> State {
        State::from_u8(self.state.load(Ordering::Acquire))
    }

    fn set_state(&self, s: State) {
        self.state.store(s as u8, Ordering::Release);
    }

    // --- control (message thread) -------------------------------------------------------------

    /// Stopped: play from here (the start is anchored). Paused: resume. Recording: left alone.
    pub fn play(&self) {
        match self.state() {
            State::Stopped => {
                self.play_start
                    .store(self.position.load(Ordering::Acquire), Ordering::Release);
                self.set_state(State::Playing);
            }
            State::Paused => self.set_state(State::Playing),
            _ => {}
        }
    }

    pub fn pause(&self) {
        if self.state() == State::Playing {
            self.set_state(State::Paused);
        }
    }

    /// Stops, then moves the playhead as `PostStop` says; a redundant stop moves nothing.
    pub fn stop(&self) {
        let was_playing = self.state() != State::Stopped;
        self.set_state(State::Stopped); // first: advance() is a no-op from here
        if !was_playing {
            return;
        }
        match self.post_stop() {
            PostStop::ReturnToStart => self
                .position
                .store(self.play_start.load(Ordering::Acquire), Ordering::Release),
            PostStop::ReturnToOrigin => self.position.store(0, Ordering::Release),
            PostStop::Stay => {}
        }
    }

    pub fn record(&self) {
        if self.state() == State::Stopped {
            self.play_start
                .store(self.position.load(Ordering::Acquire), Ordering::Release);
        }
        self.set_state(State::Recording);
    }

    /// Playing pauses, recording stops (there is no paused recording), otherwise play.
    pub fn toggle_play_pause(&self) {
        match self.state() {
            State::Playing => self.pause(),
            State::Recording => self.stop(),
            State::Paused | State::Stopped => self.play(),
        }
    }

    pub fn set_post_stop(&self, p: PostStop) {
        self.post_stop.store(p as u8, Ordering::Release);
    }

    pub fn post_stop(&self) -> PostStop {
        match self.post_stop.load(Ordering::Acquire) {
            1 => PostStop::ReturnToStart,
            2 => PostStop::ReturnToOrigin,
            _ => PostStop::Stay,
        }
    }

    pub fn play_start(&self) -> SampleCount {
        self.play_start.load(Ordering::Acquire)
    }

    pub fn is_playing(&self) -> bool {
        matches!(self.state(), State::Playing | State::Recording)
    }

    pub fn is_paused(&self) -> bool {
        self.state() == State::Paused
    }

    pub fn is_recording(&self) -> bool {
        self.state() == State::Recording
    }

    // --- the playhead ---------------------------------------------------------------------------

    /// Moves the playhead by a block; audio thread only, nothing while stopped or paused. A loop
    /// wraps back into `[start, end)` (block-granular).
    pub fn advance(&self, num_samples: i32) {
        if !self.is_playing() {
            return;
        }
        let pos = self.advanced(self.position.load(Ordering::Acquire), num_samples);
        self.position.store(pos, Ordering::Release);
    }

    /// Where a playing block of `num_samples` from `pos` leaves the playhead, the loop's wrap
    /// included: what `advance` moves to, and what the render-ahead side expects next.
    pub fn advanced(&self, pos: SampleCount, num_samples: i32) -> SampleCount {
        let mut pos = pos + i64::from(num_samples);
        if self.loop_enabled.load(Ordering::Acquire) {
            let (ls, le) = (self.loop_start(), self.loop_end());
            if le > ls && pos >= le {
                pos = ls + (pos - ls) % (le - ls);
            }
        }
        pos
    }

    /// Locates; while paused it also re-anchors where stop returns to.
    pub fn set_position(&self, pos: SampleCount) {
        self.position.store(pos, Ordering::Release);
        if self.state() == State::Paused {
            self.play_start.store(pos, Ordering::Release);
        }
    }

    pub fn position(&self) -> SampleCount {
        self.position.load(Ordering::Acquire)
    }

    pub fn position_seconds(&self) -> f64 {
        let sr = self.sample_rate.load();
        if sr > 0.0 {
            self.position() as f64 / sr
        } else {
            0.0
        }
    }

    pub fn position_beats(&self) -> f64 {
        self.seconds_to_beats(self.position_seconds())
    }

    // --- the maps -------------------------------------------------------------------------------

    /// Publishes the tempo curve (message thread), and the nominal tempo with it. The generation
    /// moves only when the map's shape did: every cached picture keyed on it is redrawn otherwise.
    pub fn set_tempo_map(&self, m: TempoMap) {
        let moved = !self.tempo.load().has_same_shape_as(&m);
        self.tempo_bpm.store(m.tempo_at(0.0));
        let old = self.tempo.swap(Arc::new(m));
        if let Ok(mut r) = self.retired.lock() {
            r.tempo = Some(old);
        }
        if moved {
            self.tempo_generation.fetch_add(1, Ordering::Release);
        }
    }

    /// The current tempo map snapshot.
    pub fn tempo_map(&self) -> Arc<TempoMap> {
        self.tempo.load_full()
    }

    /// Bumped by every `set_tempo_map` that moved the map.
    pub fn tempo_map_generation(&self) -> u32 {
        self.tempo_generation.load(Ordering::Acquire)
    }

    pub fn set_meter_map(&self, m: MeterMap) {
        let old = self.meter.swap(Arc::new(m));
        if let Ok(mut r) = self.retired.lock() {
            r.meter = Some(old);
        }
    }

    pub fn meter_map(&self) -> Arc<MeterMap> {
        self.meter.load_full()
    }

    pub fn seconds_to_beats(&self, seconds: f64) -> f64 {
        self.tempo.load().time_to_beat(seconds)
    }

    pub fn beats_to_seconds(&self, beats: f64) -> f64 {
        self.tempo.load().beat_to_time(beats)
    }

    /// The nominal tempo (the tempo at beat 0).
    pub fn set_tempo(&self, bpm: f64) {
        self.tempo_bpm.store(bpm);
    }

    pub fn tempo(&self) -> f64 {
        self.tempo_bpm.load()
    }

    /// Tempo, beat position, loop edges and meter at a point, all from one snapshot of each map.
    /// Audio-thread safe: a load, no lock.
    pub fn timing_at(
        &self,
        pos: SampleCount,
        loop_from: SampleCount,
        loop_to: SampleCount,
    ) -> MusicalTiming {
        let sr = self.rate();
        let tempo = self.tempo.load();
        let ppq = tempo.time_to_beat(pos as f64 / sr);
        MusicalTiming {
            bpm: tempo.tempo_at(ppq),
            ppq,
            loop_start_ppq: tempo.time_to_beat(loop_from as f64 / sr),
            loop_end_ppq: tempo.time_to_beat(loop_to as f64 / sr),
            sig: self.meter.load().meter_at(ppq),
        }
    }

    /// The tempo at a point on the timeline.
    pub fn tempo_at_samples(&self, pos: SampleCount) -> f64 {
        let tempo = self.tempo.load();
        tempo.tempo_at(tempo.time_to_beat(pos as f64 / self.rate()))
    }

    // --- punch and loop -------------------------------------------------------------------------

    pub fn set_punch_enabled(&self, e: bool) {
        self.punch_enabled.store(e, Ordering::Release);
    }
    pub fn is_punch_enabled(&self) -> bool {
        self.punch_enabled.load(Ordering::Acquire)
    }
    pub fn set_punch(&self, punch_in: SampleCount, punch_out: SampleCount) {
        self.punch_in.store(punch_in, Ordering::Release);
        self.punch_out.store(punch_out, Ordering::Release);
    }
    pub fn punch_in(&self) -> SampleCount {
        self.punch_in.load(Ordering::Acquire)
    }
    pub fn punch_out(&self) -> SampleCount {
        self.punch_out.load(Ordering::Acquire)
    }
    pub fn set_loop_enabled(&self, e: bool) {
        self.loop_enabled.store(e, Ordering::Release);
    }
    pub fn is_loop_enabled(&self) -> bool {
        self.loop_enabled.load(Ordering::Acquire)
    }
    pub fn set_loop(&self, start: SampleCount, end: SampleCount) {
        self.loop_start.store(start, Ordering::Release);
        self.loop_end.store(end, Ordering::Release);
    }
    pub fn loop_start(&self) -> SampleCount {
        self.loop_start.load(Ordering::Acquire)
    }
    pub fn loop_end(&self) -> SampleCount {
        self.loop_end.load(Ordering::Acquire)
    }
    /// Looping is on and the region is valid.
    pub fn is_looping(&self) -> bool {
        self.is_loop_enabled() && self.loop_end() > self.loop_start()
    }
}
