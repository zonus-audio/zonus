//! The performance panel in the app: while it is in a window,
//! the engine measures its tracks, devices and threads, and four times a second the panel shows
//! what was measured since the last look (`zonus_app_core::performance`). Closed, the engine
//! measures only the block, as the status bar's meter needs.

use std::time::{Duration, Instant};

use zonus_app_core::performance::{DeviceFacts, PerformanceModel};
use zonus_app_core::performance_memory::memory_rows;
use zonus_app_core::performance_other::{FrameMeter, OtherFacts, other_rows};
use zonus_ui::Ui;

use super::ZonusApp;

/// How often the panel reads the engine's figures.
pub(crate) const TICK: Duration = Duration::from_millis(250);

/// The panel's state beside the engine: its history, and when it last read.
#[derive(Default)]
pub(crate) struct PerfState {
    model: PerformanceModel,
    last: Option<Instant>,
    /// The interface thread's frames and Zonus's own callbacks (`App::frame`, `gui.rs`).
    pub(crate) frames: FrameMeter,
    /// The streamed sources' misses at the last look, for those since.
    misses: u64,
}

impl ZonusApp {
    /// Whether the layout shows the panel (a panel taken out of the dock keeps its view until
    /// the window is laid out again, so the view's presence does not say).
    fn performance_shown(&self) -> bool {
        self.model
            .layout
            .is_shown(zonus_app_core::dock_layout::PERFORMANCE)
            && self.views.iter().any(|(_, v)| v.performance.is_some())
    }

    /// The panel brought up to date when its tick is due; when to look again (none while it is
    /// not in any window, and the engine stops measuring for it).
    pub(crate) fn tick_performance(&mut self, ui: &mut Ui, now: Instant) -> Option<Instant> {
        let perf = self.audio.handle.live().perf();
        if !self.performance_shown() {
            perf.set_enabled(false);
            self.performance.last = None;
            return None;
        }
        if !perf.enabled() {
            perf.set_enabled(true);
            let _ = perf.snapshot(); // what was measured before it opened is not its
            let _ = self.performance.frames.take();
            self.performance.misses = self.audio.handle.stream_facts().misses;
            self.performance.last = Some(now);
            return Some(now + TICK);
        }
        let last = self.performance.last.unwrap_or(now);
        if now < last + TICK {
            return Some(last + TICK);
        }
        let snap = perf.snapshot();
        let interval = u64::try_from(now.duration_since(last).as_nanos()).unwrap_or(u64::MAX);
        let xruns = self.audio.handle.live().xruns();
        let device = self.audio.config.as_ref().map(|c| DeviceFacts {
            sample_rate: c.sample_rate,
            buffer: c.max_frames,
            latency: c.latency.input_frames + c.latency.output_frames,
        });
        let project = &self.session.project;
        let mut view = self
            .performance
            .model
            .update(&snap, interval, xruns, device, |id| {
                project.track_box(id).map(|_| project.track_name(id))
            });
        let streams = self.audio.handle.stream_facts();
        let library = self.arrangement.spectral.library();
        let facts = OtherFacts {
            frames: self.performance.frames.take(),
            interval_ms: interval as f32 / 1.0e6,
            streamed_files: streams.sources,
            stream_misses: streams.misses.saturating_sub(self.performance.misses),
            recording: self.audio.transport().is_recording(),
            recording_dropped: self.audio.handle.recording_dropped_frames(),
            stretches_waiting: self.audio.handle.stretches_pending(),
            spectral_waiting: library.map_or(0, |l| l.pending_count()),
        };
        self.performance.misses = streams.misses;
        view.other = other_rows(&facts);
        view.memory = memory_rows(
            zonus_engine::perf::process_memory(),
            &self.audio.handle.memory_facts(),
            self.session.project.graph().history_steps(),
        );
        for (_, v) in &self.views {
            if let Some(p) = v.performance.as_ref() {
                p.show(ui, &view);
            }
        }
        self.performance.last = Some(now);
        Some(now + TICK)
    }
}
