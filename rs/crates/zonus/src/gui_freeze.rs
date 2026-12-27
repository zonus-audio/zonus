//! Freeze and Unfreeze Track (C++ `MainComponent::toggleFreezeTrack`): the selected track rendered
//! through its chain up to its fader, trimmed to what sounds, written into the bundle's freeze
//! folder and played from there instead; unfreezing drops the flag and the file.
//!
//! The render runs on an offline build of its own, stepped in the idle turns behind a progress
//! window with Cancel (C++ `runWithProgress`), as Export Audio's is. The window is not modal, so a
//! project changed while it renders would be frozen as it was before the change: such a render is
//! dropped, and the person told to freeze again.

use std::path::PathBuf;
use std::time::{Duration, Instant};

use zonus_app_core::commands::{self, CommandId};
use zonus_app_core::progress::ProgressJob;
use zonus_app_ui::progress_view::ProgressView;
use zonus_box::{HistoryMark, Uuid};
use zonus_engine::freeze::FreezeRender;
use zonus_engine::freeze_store::ParkedFreezes;
use zonus_engine::offline_build::OfflineEngine;
use zonus_model::freeze_files;
use zonus_model::schema::key;
use zonus_ui::WindowKey;
use zonus_ui_winit::AlertLevel;

use super::export::keep_progress_window;
use super::{Host, ZonusApp};

/// The least tail a freeze renders past the track's last clip, before trimming to what sounds:
/// a long reverb must not be cut off mid-air (C++ `kFreezeTailSeconds`).
const FREEZE_TAIL_SECONDS: f64 = 30.0;

/// How long one idle turn renders before the window gets to draw and Cancel to be heard.
const SLICE: Duration = Duration::from_millis(15);

/// A freeze under way.
#[derive(Default)]
pub struct FreezeState {
    job: Option<FreezeJob>,
    /// The captures of unfrozen tracks, for an Undo (C++ keeps them cached on the track).
    pub(crate) parked: ParkedFreezes,
}

struct FreezeJob {
    /// The render's own build of the project; dropped after the render.
    off: OfflineEngine,
    render: FreezeRender,
    track: Uuid,
    file: PathBuf,
    rate: f64,
    /// The project as the render began: any edit since and the capture is not of it.
    mark: HistoryMark,
    progress: ProgressJob,
    started: Instant,
    window: Option<(WindowKey, ProgressView)>,
}

/// How a freeze ended.
enum Ended {
    Frozen,
    Silent,
    Cancelled,
    Changed,
    /// It could not start, or the render failed.
    Failed(String),
    /// The capture could not be written.
    NotWritten(String),
}

impl ZonusApp {
    /// Freeze / Unfreeze Track on the selected track; false for any other command.
    pub(crate) fn freeze_command(&mut self, host: &mut dyn Host, id: CommandId) -> bool {
        if id != commands::FREEZE_SELECTED_TRACK {
            return false;
        }
        if self.freezing() {
            self.status(
                host.ui(),
                "A track is being frozen: wait for it, or cancel it",
            );
            return true;
        }
        if let Some(t) = self.view.selected_track() {
            self.toggle_freeze(host, t);
        }
        true
    }

    fn toggle_freeze(&mut self, host: &mut dyn Host, track: Uuid) {
        let p = &mut self.session.project;
        let frozen = p
            .track_box(track)
            .is_some_and(|b| b.get(key::FROZEN).to_bool());
        let file = freeze_files::file_for(p.project_id(), track, p.freeze_dir());
        if frozen {
            // The file goes with the flag: nothing is left claiming a freeze. The audio is kept in
            // memory first, so an Undo is one click back rather than another render.
            self.fx.freeze.parked.park(p, track);
            p.set_track_frozen(track, false);
            let _ = std::fs::remove_file(&file);
            self.after_freeze(host);
            return;
        }
        // The refusals first, then the drafts finished, in C++'s order (`toggleFreezeTrack`:
        // `canFreezeTrack` and the content range, then `finaliseStretchesForRender`,
        // `MainComponentMedia.cpp:408`): a freeze that is refused renders nothing.
        if let Err(e) = self.refuse_freeze(track) {
            self.end_freeze(host, None, Ended::Failed(e));
            return;
        }
        if let Err(e) = self.upgrade_stretches_to_final_quality() {
            self.end_freeze(host, None, Ended::Failed(e));
            return;
        }
        let p = &mut self.session.project;
        let rate = self.audio.rate();
        let tail = (self
            .model
            .settings
            .export_tail_seconds
            .max(FREEZE_TAIL_SECONDS)
            * rate) as i64;
        let mark = p.graph().history_mark();
        let name = p.track_name(track);
        match self.audio.handle.begin_track_freeze(p, track, tail) {
            Ok((off, render)) => {
                let mut progress = ProgressJob::new("Freezing track\u{2026}", true);
                progress.set_status(name);
                self.fx.freeze.job = Some(FreezeJob {
                    off,
                    render,
                    track,
                    file,
                    rate,
                    mark,
                    progress,
                    started: Instant::now(),
                    window: None,
                });
            }
            Err(e) => self.end_freeze(host, None, Ended::Failed(e)),
        }
    }

    /// Why `track` cannot be frozen, or has nothing to freeze: the two refusals `begin_track_freeze`
    /// makes after it has built the project (`can_freeze_track`, and a content range that is empty),
    /// asked of the boxes so they can come before the stretches are finished.
    fn refuse_freeze(&self, track: Uuid) -> Result<(), String> {
        let p = &self.session.project;
        p.can_freeze_track(track)?;
        if p.clip_ids(track).is_empty()
            && p.comp_group_ids(track).is_empty()
            && p.midi_clip_ids(track).is_empty()
        {
            return Err("This track has nothing on it to render.".into());
        }
        Ok(())
    }

    /// Cancel in the freeze's progress window.
    pub(crate) fn freeze_action(&mut self, action: &zonus_ui::Action) -> bool {
        let Some(job) = &mut self.fx.freeze.job else {
            return false;
        };
        let pressed = (job.window.as_ref()).is_some_and(|(_, v)| v.cancel_pressed(action));
        if pressed {
            job.progress.cancel();
        }
        pressed
    }

    /// A slice of the freeze rendered, its window kept current, a Cancel heard; when it is done,
    /// the capture kept and the track frozen. When to come back, while it runs.
    pub(crate) fn poll_freeze(&mut self, host: &mut dyn Host, now: Instant) -> Option<Instant> {
        let mut job = self.fx.freeze.job.take()?;
        if job.progress.cancelled() {
            job.render.cancel(&mut job.off.engine);
            self.end_freeze(host, job.window.take(), Ended::Cancelled);
            return None;
        }
        let until = Instant::now() + SLICE;
        while !job.render.is_done() && Instant::now() < until {
            match job.render.step(&mut job.off.engine, 1) {
                Ok(p) => job.progress.set_progress(p),
                Err(e) => {
                    job.render.cancel(&mut job.off.engine);
                    self.end_freeze(host, job.window.take(), Ended::Failed(e));
                    return None;
                }
            }
        }
        if !job.render.is_done() {
            keep_progress_window(host, &mut job.window, &mut job.progress, job.started);
            self.fx.freeze.job = Some(job);
            return Some(now);
        }
        let FreezeJob {
            mut off,
            render,
            track,
            file,
            rate,
            mark,
            window,
            ..
        } = job;
        let captured = render.finish(&mut off.engine);
        drop(off);
        let changed = self.session.project.graph().history_mark() != mark
            || self.session.project.track_box(track).is_none();
        let ended = match captured {
            _ if changed => Ended::Changed,
            None => Ended::Silent,
            // The file first, then the flag: a track claiming a freeze whose file failed would
            // unfreeze itself on the next load.
            Some((audio, start)) => {
                match zonus_engine::freeze_store::write(&file, &audio, rate, start) {
                    Ok(()) => {
                        self.fx.freeze.parked.forget(track);
                        self.session.project.set_track_frozen(track, true);
                        Ended::Frozen
                    }
                    Err(e) => Ended::NotWritten(e),
                }
            }
        };
        self.end_freeze(host, window, ended);
        None
    }

    fn end_freeze(
        &mut self,
        host: &mut dyn Host,
        window: Option<(WindowKey, ProgressView)>,
        ended: Ended,
    ) {
        if let Some((win, _)) = window {
            host.close_window(win);
        }
        match ended {
            Ended::Frozen => self.after_freeze(host),
            Ended::Cancelled => {}
            Ended::Silent => {
                let text =
                    "This track renders to silence, so there is nothing a freeze could play.";
                self.ask(host, AlertLevel::Info, "Nothing to freeze", text, &[]);
            }
            Ended::Changed => {
                let text = "The project changed while the track was being frozen, so the \
                            render no longer matches it and was not kept. Freeze it again.";
                self.ask(host, AlertLevel::Info, "Freeze not kept", text, &[]);
            }
            Ended::Failed(e) => {
                let title = if e.contains("nothing on it") {
                    "Nothing to freeze"
                } else {
                    "Cannot freeze this track"
                };
                self.ask(host, AlertLevel::Info, title, &e, &[]);
            }
            Ended::NotWritten(e) => {
                self.ask(host, AlertLevel::Warning, "Freeze failed", &e, &[]);
            }
        }
    }

    fn after_freeze(&mut self, host: &mut dyn Host) {
        if let Err(e) = self.adopt_engine() {
            eprintln!("zonus: {e}");
        }
        self.ctx.selected_track_frozen = self.selected_track_frozen();
        self.refresh_arrangement(host.ui());
        for (_, v) in &mut self.views {
            v.refresh(host.ui(), &self.model, &self.ctx);
        }
        self.show_title(host);
    }

    /// After an Undo or Redo: the capture files of unfrozen tracks made to match their flags.
    pub(crate) fn reconcile_freezes(&mut self) {
        for t in self.fx.freeze.parked.reconcile(&self.session.project) {
            eprintln!("zonus: cannot write the frozen audio of track {t:?} back");
        }
    }

    /// A freeze under way.
    pub(crate) fn freezing(&self) -> bool {
        self.fx.freeze.job.is_some()
    }

    /// The freeze's progress window, while it is up.
    #[cfg(test)]
    pub(crate) fn freeze_window(&self) -> Option<WindowKey> {
        (self.fx.freeze.job.as_ref()).and_then(|j| j.window.as_ref().map(|(w, _)| *w))
    }

    /// The progress window up now, as a slow render's comes up (`keep_progress_window`).
    #[cfg(test)]
    pub(crate) fn show_freeze_window(&mut self, host: &mut dyn Host) {
        if let Some(j) = &mut self.fx.freeze.job {
            j.started -= Duration::from_secs(1);
            keep_progress_window(host, &mut j.window, &mut j.progress, j.started);
        }
    }

    /// The selected track is frozen: Freeze reads Unfreeze.
    pub(crate) fn selected_track_frozen(&self) -> bool {
        self.view.selected_track().is_some_and(|t| {
            self.session
                .project
                .track_box(t)
                .is_some_and(|b| b.get(key::FROZEN).to_bool())
        })
    }
}
