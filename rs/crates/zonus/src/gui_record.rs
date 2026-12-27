//! Recording in the app (C++ `MainComponent::handleRecord`, `handleStop`): Record starts a pass on
//! the armed tracks, the lanes show it growing, and a stop -- Stop, or Play/Stop while recording
//! or counting in -- closes it; once the audio thread has handed the takes back they are placed
//! (`record_placement`) as one undo step each, their audio moved into the project's media.

use std::path::PathBuf;
use std::time::{Duration, Instant};

use zonus_app_core::commands::{self, CommandId};
use zonus_app_core::record_placement::{self as rp, StopContext};
use zonus_engine::live_record::{RecordOptions, RecordedTake};
use zonus_model::project::ImportedFile;
use zonus_ui::Ui;
use zonus_ui_winit::AlertLevel;

use super::{Host, ZonusApp};

/// How often the loop looks for the takes of a stopped pass.
const POLL: Duration = Duration::from_millis(20);

/// Where a pass writes its files until they are moved into the project's media.
fn record_dir() -> PathBuf {
    std::env::temp_dir().join("Zonus").join("Recording")
}

impl ZonusApp {
    pub(crate) fn recording(&self) -> bool {
        self.audio.handle.is_recording_pass_open() || self.audio.handle.live().is_counting_in()
    }

    /// Record, Stop and Play/Stop while recording, and Panic (here because a pass under way is
    /// ended and kept first); false for any other command.
    pub(crate) fn record_command(&mut self, host: &mut dyn Host, id: CommandId) -> bool {
        match id {
            commands::TRANSPORT_RECORD => {
                if !self.recording() {
                    self.start_record(host);
                }
                true
            }
            commands::TRANSPORT_STOP | commands::TRANSPORT_PLAY_STOP if self.recording() => {
                self.stop_record();
                true
            }
            // 0 -> 1 -> 2 -> 0 bars, kept in `ui.json` (C++ `cycleCountIn`).
            commands::CYCLE_COUNT_IN => {
                let bars = &mut self.model.settings.metronome_count_in_bars;
                *bars = zonus_app_core::transport_commands::next_count_in(*bars);
                self.ctx.count_in_bars = *bars;
                self.store_metronome_settings();
                for (_, v) in &mut self.views {
                    v.refresh(host.ui(), &self.model, &self.ctx);
                }
                true
            }
            // C++ `AudioEngine::panic`: the transport and the audition stopped, all notes off to
            // every MIDI output, every track's DSP and FX tails silenced.
            commands::PANIC => {
                if self.recording() {
                    self.stop_record();
                }
                if let Err(e) = self.audio.handle.panic() {
                    eprintln!("zonus: panic: {e}");
                }
                true
            }
            _ => false,
        }
    }

    fn start_record(&mut self, host: &mut dyn Host) {
        let device = self
            .audio
            .device
            .as_ref()
            .map(|d| d.name.clone())
            .unwrap_or_default();
        let s = &self.audio_settings;
        let opts = RecordOptions {
            count_in_bars: self.model.settings.metronome_count_in_bars.max(0),
            bit_depth: self.session.project.record_bit_depth() as u16,
            dir: record_dir(),
            input_offset: i64::from(s.input_latency_offset_for(&device)),
            output_offset: i64::from(s.output_latency_offset_for(&device)),
            // A take from a satellite (or the input device of a split pair) is aligned with its
            // own device's offset.
            satellite_input_offsets: std::iter::once(&s.input_device)
                .chain(&s.extra_input_devices)
                .filter(|n| !n.is_empty() && **n != device)
                .map(|n| (n.clone(), i64::from(s.input_latency_offset_for(n))))
                .collect(),
        };
        if let Err(e) = std::fs::create_dir_all(&opts.dir)
            .map_err(|e| e.to_string())
            .and_then(|()| self.audio.handle.start_recording(&opts))
        {
            self.ask(host, AlertLevel::Warning, "Can't start recording", &e, &[]);
        }
    }

    /// The pass closed; the transport as it was is kept for placing its takes.
    fn stop_record(&mut self) {
        let t = self.audio.transport().clone();
        let ctx = StopContext {
            rate: self.audio.rate(),
            looping: (t.is_looping() && t.loop_end() > t.loop_start())
                .then(|| (t.loop_start(), t.loop_end() - t.loop_start())),
            punch_out: t.is_punch_enabled().then(|| t.punch_out()),
            comp_mode: self.model.settings.record_comp_mode,
            selected_comps: self.view.selected_comps().to_vec(),
        };
        if let Err(e) = self.audio.handle.stop_recording() {
            eprintln!("zonus: {e}");
        }
        self.record_stop = Some(ctx);
    }

    /// Once a frame: the recording drawn as it grows, and a stopped pass's takes placed once the
    /// audio thread has handed them back. When to look again.
    pub(crate) fn poll_record(&mut self, host: &mut dyn Host, now: Instant) -> Option<Instant> {
        self.show_live_record(host.ui());
        let ctx = self.record_stop.as_ref()?.clone();
        let Some(done) = self.audio.handle.finish_recording() else {
            return Some(now + POLL);
        };
        self.record_stop = None;
        match done {
            Ok(takes) => self.place_takes(host, &takes, &ctx),
            Err(e) => {
                self.ask(host, AlertLevel::Warning, "Recording failed", &e, &[]);
            }
        }
        None
    }

    pub(crate) fn show_live_record(&mut self, ui: &mut Ui) {
        let h = &self.audio.handle;
        let blocks = match h.record_visible_start() {
            Some(start) => {
                let t = h.transport();
                let mut now = t.position();
                if t.is_punch_enabled() {
                    now = now.min(t.punch_out());
                }
                let anchor = h.live().capture_anchor();
                self.arrangement.live_blocks(
                    &self.session.project,
                    &self.view,
                    start,
                    now,
                    anchor,
                    &|track| h.record_trail(track),
                )
            }
            None => Vec::new(),
        };
        if let Some(panel) = self.main_arrangement() {
            panel.show_live_record(ui, blocks);
        }
    }

    fn place_takes(&mut self, host: &mut dyn Host, takes: &[RecordedTake], ctx: &StopContext) {
        let mut failures = Vec::new();
        for take in takes {
            if take.midi_overflowed {
                failures.push(
                    "A MIDI take held more events than the recorder had room for; its end was not kept."
                        .to_string(),
                );
            }
            if take.dropped_frames > 0 {
                failures.push(format!(
                    "{} frames of a take were lost: the disk did not keep up.",
                    take.dropped_frames
                ));
            }
            let Some(file) = take.file.as_ref() else {
                rp::place_midi_take(&mut self.session.project, take, ctx);
                continue;
            };
            match self.adopt_recording(file) {
                Ok(media) => {
                    rp::place_audio(&mut self.session.project, take, &media, ctx);
                    // Only once the audio is somewhere else: a failed move keeps the recording.
                    let _ = std::fs::remove_file(file);
                }
                Err(e) => failures.push(format!("{}: {e}", file.display())),
            }
        }
        if let Err(e) = self.adopt_engine() {
            eprintln!("zonus: {e}");
        }
        self.refresh_arrangement(host.ui());
        self.show_title(host);
        if !failures.is_empty() {
            let text = failures.join("\n");
            self.ask(host, AlertLevel::Warning, "Recording", &text, &[]);
        }
    }

    /// A take's file moved into the project's media (copied, or converted to the engine's rate),
    /// as an import does, under a `rec_` name.
    fn adopt_recording(&mut self, file: &std::path::Path) -> Result<ImportedFile, String> {
        let (media, peaks) = self.import_folders();
        let rate = self.audio.rate();
        let read_ahead = zonus_media::source::ReadAhead::start();
        let mut target = zonus_media::import::StreamTarget::new(media, &read_ahead);
        target.peaks_dir = Some(peaks);
        target.name_prefix = "rec".into();
        let i = zonus_media::import::import_file(file, rate, Some(&target), &mut |_| {})
            .map_err(|e| e.to_string())?;
        let media = i
            .file
            .media
            .as_deref()
            .and_then(|m| m.file_name())
            .map(|n| n.to_string_lossy().into_owned());
        let Some(media) = media else {
            return Err("it could not be put into the project's media".into());
        };
        Ok(ImportedFile {
            name: i.name,
            length: i.source.len() as i64,
            source_file: String::new(),
            source_rate: i.source_rate,
            media,
        })
    }
}
