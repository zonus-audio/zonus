//! File > Export Audio (C++ `MainComponent::exportAudioFile` and `runExport`): the dialog in a window
//! of its own, then where to write the file, then the choice rendered through an offline build of
//! the whole project (lane A2's `offline_engine`: stretches at final quality, the playing devices'
//! state) to WAV files, behind a progress window with Cancel. The agent's render tool uses the
//! same export job. The model is `zonus-app-core`'s `export_audio` and `progress`.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use zonus_agent_protocol::{
    AgentError, Failure, RenderRequest, RenderResponse, RenderTarget, ReplyBody,
};
use zonus_app_core::agent::render_bounds;
use zonus_app_core::commands::{self, CommandId};
use zonus_app_core::export_audio::{
    BIT_DEPTHS, ExportChoice, ExportOutput, ExportRange, ExportScene, MAX_TAIL_SECONDS,
    finished_text, is_audio_track, nothing_to_export, plan, stem_tracks, wav_path,
};
use zonus_app_core::progress::ProgressJob;
use zonus_app_core::ui_settings::UiSettings;
use zonus_app_ui::export_audio_view::{self, ExportAudioView, ExportDialogAction};
use zonus_app_ui::progress_view::{self, ProgressView};
use zonus_box::Uuid;
use zonus_engine::offline_build::OfflineEngine;
use zonus_engine::offline_renderer::{FileRender, Options, RenderSource};
use zonus_ui::{Size, Ui, WindowKey};
use zonus_ui_winit::{AlertLevel, FileDialog, WindowSpec};

use super::agent::{refused, wire_reply};
use super::{Host, ZonusApp};
use crate::agent_endpoint::Answer;

const TITLE: &str = "Export Audio";

/// The export dialog, the choice waiting for a file, and a render under way.
#[derive(Default)]
pub struct ExportState {
    dialog: Option<(WindowKey, ExportAudioView)>,
    close_dialog: bool,
    /// Export... pressed: where to write it is asked where the host is at hand.
    requested: Option<(ExportChoice, ExportOutput)>,
    job: Option<ExportJob>,
}

/// How long one idle turn renders before the window gets to draw and Cancel to be heard.
const SLICE: Duration = Duration::from_millis(15);

struct ExportJob {
    /// The render's own build of the project; dropped after the render.
    off: OfflineEngine,
    render: FileRender,
    files: Vec<PathBuf>,
    reply: Option<Answer>,
    progress: ProgressJob,
    started: Instant,
    window: Option<(WindowKey, ProgressView)>,
}

enum Targets {
    Master,
    Tracks(Vec<Uuid>),
    Stems(Vec<Uuid>),
}

impl Targets {
    fn uses_folder(&self) -> bool {
        match self {
            Self::Master => false,
            Self::Tracks(tracks) => tracks.len() > 1,
            Self::Stems(_) => true,
        }
    }
}

impl ExportState {
    /// The export dialog's window, while it is open.
    #[cfg(test)]
    pub fn dialog_window(&self) -> Option<WindowKey> {
        self.dialog.as_ref().map(|(w, _)| *w)
    }
}

impl ZonusApp {
    /// Export Audio...; false for any other command.
    pub(crate) fn export_command(&mut self, host: &mut dyn Host, id: CommandId) -> bool {
        if id != commands::EXPORT_AUDIO {
            return false;
        }
        self.open_export_dialog(host);
        true
    }

    /// The loop region, in samples, when one is set (C++ read the transport's, enabled or not).
    fn export_loop(&self) -> Option<(i64, i64)> {
        let t = self.audio.transport();
        (t.loop_end() > t.loop_start()).then(|| (t.loop_start(), t.loop_end()))
    }

    fn open_export_dialog(&mut self, host: &mut dyn Host) {
        if self.fx.export.job.is_some() {
            return;
        }
        let rate = self.audio.rate();
        let p = &self.session.project;
        let end = zonus_app_core::arrangement::content_end_seconds(p, &p.tempo_map());
        let looped = self
            .export_loop()
            .map(|(f, t)| (f as f64 / rate, t as f64 / rate));
        let scene = ExportScene::new(
            end,
            looped,
            ExportChoice::from_settings(&self.model.settings),
        )
        .with_project(p, &self.view);
        if let Some((title, text)) = nothing_to_export(rate, end)
            && (rate <= 0.0 || scene.choice.range == ExportRange::Whole)
        {
            self.ask(host, AlertLevel::Info, title, text, &[]);
            return;
        }
        if let Some((win, _)) = self.fx.export.dialog.take() {
            host.close_window(win);
        }
        let (w, h) = export_audio_view::SIZE;
        let Some(win) = host.open_window(WindowSpec::new(TITLE, Size::new(w, h))) else {
            return;
        };
        let Some(root) = host.ui().root(win) else {
            return;
        };
        match ExportAudioView::build(host.ui(), root, &scene) {
            Some(view) => self.fx.export.dialog = Some((win, view)),
            None => host.close_window(win),
        }
    }

    /// An action of the export dialog's or of its progress window's.
    pub(crate) fn export_action(&mut self, ui: &mut Ui, action: &zonus_ui::Action) -> bool {
        if let Some(job) = &mut self.fx.export.job
            && let Some((_, view)) = &job.window
            && view.cancel_pressed(action)
        {
            job.progress.cancel();
            return true;
        }
        let Some((win, view)) = &self.fx.export.dialog else {
            return false;
        };
        if ui.window_of(action.source) != Some(*win) {
            return false;
        }
        match view.on_action(ui, action) {
            Some(ExportDialogAction::Export(choice, output)) => {
                choice.store(&mut self.model.settings);
                if let Some(dir) = &self.model.dir
                    && let Err(e) = UiSettings::update_file(dir, |s| choice.store(s))
                {
                    eprintln!("zonus: the export settings were not saved: {e}");
                }
                self.fx.export.requested = Some((choice, output));
                self.fx.export.close_dialog = true;
            }
            Some(ExportDialogAction::Cancel) => self.fx.export.close_dialog = true,
            None => {}
        }
        true
    }

    /// The dialog closed when it is done with, and an Export... asked where to and run.
    pub(crate) fn open_requested_export(&mut self, host: &mut dyn Host) {
        if std::mem::take(&mut self.fx.export.close_dialog)
            && let Some((win, _)) = self.fx.export.dialog.take()
        {
            host.close_window(win);
        }
        let Some((choice, output)) = self.fx.export.requested.take() else {
            return;
        };
        let project = &self.session.project;
        let targets = match output {
            ExportOutput::Master => Targets::Master,
            ExportOutput::Stems => self.export_stems(),
            ExportOutput::SelectedTracks => Targets::Tracks(
                project
                    .tracks()
                    .into_iter()
                    .filter(|&id| self.view.is_track_selected(id) && is_audio_track(project, id))
                    .collect(),
            ),
        };
        self.confirm_export_devices(host, move |app, host, accepted| {
            if !accepted {
                return;
            }
            let Some(path) = app.choose_export_path(host, &targets, false) else {
                return;
            };
            match app.begin_export(&path, &choice, &targets, !targets.uses_folder()) {
                Ok(job) => app.fx.export.job = Some(job),
                Err(error) => {
                    app.ask(host, AlertLevel::Warning, "Export failed", &error, &[]);
                }
            }
        });
    }

    fn export_stems(&self) -> Targets {
        Targets::Stems(stem_tracks(&self.session.project))
    }

    fn choose_export_path(
        &self,
        host: &mut dyn Host,
        targets: &Targets,
        agent: bool,
    ) -> Option<PathBuf> {
        let main = self.main_window()?;
        if targets.uses_folder() {
            let title = if agent {
                "Agent render: choose a folder for the WAV files"
            } else {
                "Export WAV files to..."
            };
            host.pick_folder(main, &FileDialog::new().title(title))
        } else {
            let title = if agent {
                "Agent render: save WAV audio to..."
            } else {
                "Export audio to..."
            };
            let name = match targets {
                Targets::Tracks(tracks) => tracks.first().map_or_else(
                    || self.session.name(),
                    |&id| self.session.project.track_name(id),
                ),
                _ => self.session.name(),
            };
            host.save_file(
                main,
                &FileDialog::new()
                    .title(title)
                    .file_name(format!("{}.wav", file_name(&name)))
                    .filter("WAV audio", &["wav"]),
            )
            .map(|path| wav_path(&path))
        }
    }

    pub(super) fn render_for_agent(
        &mut self,
        host: &mut dyn Host,
        request: RenderRequest,
        reply: Answer,
    ) {
        let prepare = || {
            self.check_agent_edit()?;
            if self.fx.export.job.is_some()
                || self
                    .fx
                    .export
                    .dialog
                    .as_ref()
                    .is_some_and(|(win, _)| host.ui().root(*win).is_some())
            {
                return Err(Failure::Busy);
            }
            let RenderRequest::RenderAudio {
                range,
                target,
                tail_seconds,
                bit_depth,
            } = request;
            let bit_depth = i32::from(bit_depth.unwrap_or(32));
            if !BIT_DEPTHS.contains(&bit_depth) || !(0.0..=MAX_TAIL_SECONDS).contains(&tail_seconds)
            {
                return Err(refused(zonus_app_core::agent::invalid(
                    "Invalid bit depth or tail duration",
                )));
            }
            let project = &self.session.project;
            let range = match range {
                None => ExportRange::Whole,
                Some(range) => {
                    let (from, to) = render_bounds(project, range).map_err(refused)?;
                    ExportRange::Explicit(from, to)
                }
            };
            let targets = match target {
                RenderTarget::Master => Targets::Master,
                RenderTarget::Stems => self.export_stems(),
                RenderTarget::Tracks { mut track_ids } => {
                    if let Some(&track_id) = track_ids
                        .iter()
                        .find(|&&id| project.track_box(id).is_none())
                    {
                        return Err(refused(AgentError::UnknownTrack { track_id }));
                    }
                    let mut unique = std::collections::BTreeSet::new();
                    track_ids.retain(|id| unique.insert(*id));
                    if track_ids.iter().any(|&id| !is_audio_track(project, id)) {
                        return Err(refused(zonus_app_core::agent::invalid(
                            "The master and VCA tracks have no individual export",
                        )));
                    }
                    Targets::Tracks(track_ids)
                }
            };
            if matches!(&targets, Targets::Tracks(ids) | Targets::Stems(ids) if ids.is_empty()) {
                return Err(refused(zonus_app_core::agent::invalid(
                    "There are no tracks to render",
                )));
            }
            Ok((
                ExportChoice {
                    range,
                    tail_seconds,
                    bit_depth,
                },
                targets,
            ))
        };
        let (choice, targets) = match prepare() {
            Ok(prepared) => prepared,
            Err(error) => {
                reply.send(wire_reply(Err(error)));
                return;
            }
        };
        self.confirm_export_devices(host, move |app, host, accepted| {
            if !accepted {
                reply.send(wire_reply(Err(Failure::ConfirmationDeclined)));
                return;
            }
            if !reply.is_waiting() {
                return;
            }
            let Some(path) = app.choose_export_path(host, &targets, true) else {
                reply.send(wire_reply(Err(Failure::ConfirmationDeclined)));
                return;
            };
            if !reply.is_waiting() {
                return;
            }
            if path.to_str().is_none() {
                reply.send(wire_reply(Err(refused(AgentError::RenderFailed {
                    reason: "The destination cannot be represented as a UTF-8 path.".into(),
                }))));
                return;
            }
            match app.begin_export(&path, &choice, &targets, false) {
                Ok(mut job) => {
                    job.reply = Some(reply);
                    app.fx.export.job = Some(job);
                }
                Err(reason) => reply.send(wire_reply(Err(refused(AgentError::RenderFailed {
                    reason,
                })))),
            }
        });
    }

    /// C++ `Project::upgradeStretchesToFinalQuality`, which `finaliseStretchesForRender` runs for
    /// an export and a freeze: when the project drafts while working, the live tracks are rebuilt
    /// once with every stretch at final quality, and left that way until any later rebuild drafts
    /// them again. Nothing is draft with the setting off, so nothing happens.
    ///
    /// Not exactly C++: its app defers every streamable clip even here (async stretch rendering,
    /// `MainComponent.cpp:108`, `ProjectClipsStretch.cpp:268-273`), so those clips stream and are
    /// drafted again by the pump (`ProjectClipsWarp.cpp:564`); Rust renders them final and keeps
    /// them. Awaiting the person's decision (keep Rust's final, or match C++).
    pub(crate) fn upgrade_stretches_to_final_quality(&mut self) -> Result<(), String> {
        if !self.session.project.is_draft_stretch_while_editing() {
            return Ok(());
        }
        self.audio.handle.force_final_stretches(true);
        let rebuilt = self.adopt_engine();
        self.audio.handle.force_final_stretches(false);
        rebuilt
    }

    fn begin_export(
        &mut self,
        path: &Path,
        choice: &ExportChoice,
        targets: &Targets,
        replace: bool,
    ) -> Result<ExportJob, String> {
        if self.fx.export.job.is_some() {
            return Err("An audio export is already running.".into());
        }
        if self.recording() || self.audio.transport().is_recording() || self.record_stop.is_some() {
            return Err("Zonus cannot export while recording.".into());
        }
        let looped = self.export_loop();
        self.upgrade_stretches_to_final_quality()?;
        let mut off = self
            .audio
            .handle
            .offline_engine(&mut self.session.project)?;
        let rate = off.engine.sample_rate();
        let (from, to, tail) = plan(choice, off.engine.content_end(), looped, rate);
        if to <= from {
            return Err("The selected render range is empty.".into());
        }
        let opts = Options {
            from,
            to,
            tail,
            ..Options::default()
        };
        let outputs = export_files(&off, targets, path)?;
        let render = FileRender::begin_outputs(
            &mut off.engine,
            &opts,
            &outputs,
            choice.bit_depth as u16,
            replace,
        )?;
        let files = outputs.into_iter().map(|(_, file)| file).collect();
        let mut progress = ProgressJob::new("Exporting audio\u{2026}", true);
        progress.set_status(
            path.file_name()
                .map_or_else(String::new, |n| n.to_string_lossy().into_owned()),
        );
        Ok(ExportJob {
            off,
            render,
            files,
            reply: None,
            progress,
            started: Instant::now(),
            window: None,
        })
    }

    /// Render a slice, yielding for redraws and Cancel between idle turns.
    pub(crate) fn poll_export(&mut self, host: &mut dyn Host, now: Instant) -> Option<Instant> {
        let mut job = self.fx.export.job.take()?;
        if job.progress.cancelled() || job.reply.as_ref().is_some_and(|reply| !reply.is_waiting()) {
            self.complete_export(host, job, Ok(false));
            return None;
        }
        let until = Instant::now() + SLICE;
        while !job.render.is_done() && Instant::now() < until {
            match job.render.step(&mut job.off.engine, 1) {
                Ok(p) => job.progress.set_progress(p),
                Err(error) => {
                    self.complete_export(host, job, Err(error));
                    return None;
                }
            }
        }
        if job.render.is_done() {
            self.complete_export(host, job, Ok(true));
            return None;
        }
        self.fx.export.job = Some(job);
        self.show_export_progress(host);
        Some(now)
    }

    fn complete_export(
        &mut self,
        host: &mut dyn Host,
        job: ExportJob,
        ready: Result<bool, String>,
    ) {
        let ExportJob {
            mut off,
            render,
            files,
            reply,
            window,
            ..
        } = job;
        let outcome = if matches!(ready, Ok(true)) && reply.as_ref().is_none_or(Answer::is_waiting)
        {
            render.finish(&mut off.engine).map(|()| true)
        } else {
            render.cancel(&mut off.engine);
            ready.map(|_| false)
        };
        if let Some((win, _)) = window {
            host.close_window(win);
        }
        if let Some(reply) = reply {
            let result = match outcome {
                Ok(true) => Ok(ReplyBody::Render(RenderResponse::RenderAudio {
                    files: files
                        .iter()
                        .map(|file| file.to_string_lossy().into_owned())
                        .collect(),
                })),
                Ok(false) => Err(Failure::ConfirmationDeclined),
                Err(reason) => Err(refused(AgentError::RenderFailed { reason })),
            };
            reply.send(wire_reply(result));
            return;
        }
        match outcome {
            Ok(false) => {}
            Ok(true) => {
                let text = if let [file] = files.as_slice() {
                    finished_text(file)
                } else {
                    let dir = files[0].parent().unwrap_or_else(|| Path::new("."));
                    format!("{} WAV files are in {}", files.len(), dir.display())
                };
                self.ask(host, AlertLevel::Info, "Export finished", &text, &[]);
            }
            Err(error) => {
                self.ask(host, AlertLevel::Warning, "Export failed", &error, &[]);
            }
        }
    }

    /// The progress window shown once the render is slow with much of it left, and kept current.
    pub(crate) fn show_export_progress(&mut self, host: &mut dyn Host) {
        if let Some(job) = &mut self.fx.export.job {
            keep_progress_window(host, &mut job.window, &mut job.progress, job.started);
        }
    }

    /// `choice` rendered to `path` on this thread, as the idle turns render it, at once.
    #[cfg(test)]
    pub(crate) fn export_audio_to(
        &mut self,
        path: &Path,
        choice: &ExportChoice,
    ) -> Result<(), String> {
        let ExportJob {
            mut off,
            mut render,
            ..
        } = self.begin_export(&wav_path(path), choice, &Targets::Master, true)?;
        while !render.is_done() {
            render.step(&mut off.engine, 64)?;
        }
        render.finish(&mut off.engine)
    }

    /// An export under way.
    #[cfg(test)]
    pub(crate) fn exporting(&self) -> bool {
        self.fx.export.job.is_some()
    }
}

fn export_files(
    off: &OfflineEngine,
    targets: &Targets,
    path: &Path,
) -> Result<Vec<(RenderSource, PathBuf)>, String> {
    let (ids, source): (&[Uuid], fn(usize) -> RenderSource) = match targets {
        Targets::Master => return Ok(vec![(RenderSource::Master, path.to_path_buf())]),
        Targets::Tracks(ids) => (ids, RenderSource::Track),
        Targets::Stems(ids) => (ids, RenderSource::Stem),
    };
    ids.iter()
        .enumerate()
        .map(|(n, id)| {
            let (index, track) = off
                .engine
                .tracks()
                .iter()
                .enumerate()
                .find(|(_, track)| track.box_id() == *id)
                .ok_or("That track is not in the project any more.")?;
            let file = if targets.uses_folder() {
                path.join(format!("{:02} - {}.wav", n + 1, file_name(track.name())))
            } else {
                path.to_path_buf()
            };
            Ok((source(index), file))
        })
        .collect()
}

fn file_name(name: &str) -> String {
    let safe: String = name
        .chars()
        .take(48)
        .map(|c| {
            if c.is_control() || "<>:\"/\\|?*".contains(c) {
                '_'
            } else {
                c
            }
        })
        .collect();
    let safe = safe.trim_matches([' ', '.']);
    if safe.is_empty() {
        "Audio".into()
    } else {
        safe.into()
    }
}

/// A job's progress window (C++ `runWithProgress`): opened once the job has been slow with much of
/// it left, and kept current. Shared by Export Audio and Freeze.
pub(crate) fn keep_progress_window(
    host: &mut dyn Host,
    window: &mut Option<(WindowKey, ProgressView)>,
    progress: &mut ProgressJob,
    started: Instant,
) {
    if window.is_none() && progress.should_show(started.elapsed()) {
        let (w, h) = progress_view::SIZE;
        let spec = WindowSpec::new(progress.title(), Size::new(w, h));
        if let Some(win) = host.open_window(spec)
            && let Some(root) = host.ui().root(win)
        {
            *window = ProgressView::build(host.ui(), root, progress).map(|v| (win, v));
        }
    }
    if let Some((_, view)) = window {
        view.show(host.ui(), progress);
    }
}

/// A job on a thread of its own behind the progress window (C++ `runWithProgress`): how far it
/// is, the window once a slow job shows it, and the flag Cancel sets for the thread to see.
pub(crate) struct ThreadProgress {
    pub(crate) progress: ProgressJob,
    started: Instant,
    window: Option<(WindowKey, ProgressView)>,
    cancel: Arc<AtomicBool>,
}

impl ThreadProgress {
    pub(crate) fn new(title: &str) -> Self {
        Self::with_cancel(title, true)
    }

    /// One whose window offers Cancel only when `can_cancel` (a fetch that cannot stop halfway).
    pub(crate) fn with_cancel(title: &str, can_cancel: bool) -> Self {
        Self {
            progress: ProgressJob::new(title, can_cancel),
            started: Instant::now(),
            window: None,
            cancel: Arc::new(AtomicBool::new(false)),
        }
    }

    /// What the thread reads to know it was cancelled.
    pub(crate) fn flag(&self) -> Arc<AtomicBool> {
        Arc::clone(&self.cancel)
    }

    /// `action` is this window's Cancel: the job and its thread told.
    pub(crate) fn cancel_pressed(&mut self, action: &zonus_ui::Action) -> bool {
        let pressed = (self.window.as_ref()).is_some_and(|(_, v)| v.cancel_pressed(action));
        if pressed {
            self.progress.cancel();
            self.cancel.store(true, Ordering::Relaxed);
        }
        pressed
    }

    pub(crate) fn cancelled(&self) -> bool {
        self.progress.cancelled()
    }

    /// The window shown once the job is slow enough, and kept current.
    pub(crate) fn keep(&mut self, host: &mut dyn Host) {
        keep_progress_window(host, &mut self.window, &mut self.progress, self.started);
    }

    /// The job ended: its window goes.
    pub(crate) fn close(&mut self, host: &mut dyn Host) {
        if let Some((win, _)) = self.window.take() {
            host.close_window(win);
        }
    }

    #[cfg(test)]
    pub(crate) fn window(&self) -> Option<WindowKey> {
        self.window.as_ref().map(|(w, _)| *w)
    }

    /// The window up now, as a slow job's comes up.
    #[cfg(test)]
    pub(crate) fn show_now(&mut self, host: &mut dyn Host) {
        self.started -= Duration::from_secs(1);
        self.keep(host);
    }
}
