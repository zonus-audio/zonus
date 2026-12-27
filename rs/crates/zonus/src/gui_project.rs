//! The project's file commands (C++ `MainComponentProject`): New, Open, Save and the two Save As,
//! the unsaved-changes question, and a project handed to the engine when it becomes the open one.
//!
//! Save writes an opened folder bundle or archive in place, as C++ does (since 5e1c185f).

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use zonus_agent_protocol::{
    AgentError, Failure, ProjectFileRequest, ProjectFileResponse, ReplyBody,
};
use zonus_app_core::agent;
use zonus_app_core::audio_routing::{master_output_channels, merge_project_busses_into_settings};
use zonus_app_core::commands::{self, CommandId};
use zonus_app_core::recent_projects::{self, RecentChoice};
use zonus_app_core::session::{ProjectKind, Session};
use zonus_app_core::view_persist;
use zonus_engine::stretch_renders;
use zonus_ui_winit::{Alert, AlertLevel, FileDialog};

use super::agent::{refused, wire_reply};
use super::{Host, ZonusApp};
use crate::agent_endpoint::Answer;

/// How often the stretch worker is looked at while renders are waiting.
const STRETCH_POLL: Duration = Duration::from_millis(30);

impl ZonusApp {
    /// Carries out a file command; false for any other.
    pub(crate) fn project_command(&mut self, host: &mut dyn Host, id: CommandId) -> bool {
        match id {
            commands::NEW_PROJECT => self.confirm_save_then(host, |app, host| {
                app.new_project(host);
            }),
            commands::OPEN_PROJECT => self.confirm_save_then(host, |app, host| {
                let Some(w) = app.main_window() else {
                    return;
                };
                // A folder bundle or an archive; where one chooser cannot take folders, a bundle's own project.json.
                let dialog = FileDialog::new()
                    .title("Open project")
                    .filter("Zonus project", &["zonus", "json"]);
                if let Some(picked) = host.pick_file_or_folder(w, &dialog) {
                    let path = zonus_app_core::session::project_to_open(&picked);
                    app.open_and_show(host, &path);
                }
            }),
            // From the command, the save's media is copied in ahead behind a progress window
            // (`gui_save_ahead.rs`); the unsaved-changes question saves at once.
            commands::SAVE_PROJECT => match self.session.save_path().cloned() {
                Some((path, kind)) => self.write_ahead(host, path, kind),
                None => {
                    if let Some(path) = self.ask_save_path(host, ProjectKind::Folder) {
                        self.write_ahead(host, path, ProjectKind::Folder);
                    }
                }
            },
            commands::IMPORT_AUDIO => self.import_command(host),
            commands::IMPORT_REAPER_PROJECT => self.import_reaper_command(host),
            commands::IMPORT_LOGIC_PROJECT => self.import_logic_command(host),
            commands::SAVE_PROJECT_AS_FOLDER => {
                if let Some(path) = self.ask_save_path(host, ProjectKind::Folder) {
                    self.write_ahead(host, path, ProjectKind::Folder);
                }
            }
            commands::SAVE_PROJECT_AS_ARCHIVE => {
                self.save_as(host, ProjectKind::Archive);
            }
            _ => return false,
        }
        true
    }

    fn new_project(&mut self, host: &mut dyn Host) {
        self.audio.transport().stop();
        let fresh = Session::untitled(self.audio.rate(), self.audio_settings.record_bit_depth);
        self.adopt(host, fresh);
    }

    pub(super) fn project_file_for_agent(
        &mut self,
        host: &mut dyn Host,
        request: ProjectFileRequest,
        reply: Answer,
    ) {
        if let Err(error) = self.check_agent_edit() {
            reply.send(wire_reply(Err(error)));
            return;
        }
        if self.import.is_some() || self.session_import.is_some() || self.saving_ahead.is_some() {
            reply.send(wire_reply(Err(Failure::Busy)));
            return;
        }
        self.flush_surface_commits(host.ui(), Instant::now(), true);
        match request {
            ProjectFileRequest::NewProject => {
                let result = if self.session.is_dirty() {
                    Err(refused(AgentError::UnsavedChanges))
                } else {
                    self.new_project(host);
                    Ok(ReplyBody::ProjectFile(ProjectFileResponse::NewProject {
                        name: self.session.name(),
                    }))
                };
                reply.send(wire_reply(result));
            }
            ProjectFileRequest::SaveProject { folder } => {
                match self.agent_save_folder(Path::new(&folder)) {
                    Ok(path) => self.write_ahead_for_agent(host, path, reply),
                    Err(error) => reply.send(wire_reply(Err(refused(error)))),
                }
            }
        }
    }

    fn agent_save_folder(&self, path: &Path) -> Result<PathBuf, AgentError> {
        let Some((name, parent)) = path
            .file_name()
            .zip(path.parent())
            .filter(|_| path.is_absolute())
        else {
            return Err(agent::invalid(
                "Supply an absolute path to the project folder.",
            ));
        };
        let save_error = |error| AgentError::SaveFailed {
            reason: format!("{}: {error}", path.display()),
        };
        let target = parent.canonicalize().map_err(save_error)?.join(name);
        match std::fs::symlink_metadata(&target) {
            Ok(metadata) if metadata.is_dir() => {
                let current = self.session.save_path().and_then(|(path, kind)| {
                    (*kind == ProjectKind::Folder)
                        .then(|| path.canonicalize().ok())
                        .flatten()
                });
                let canonical = target.canonicalize().map_err(save_error)?;
                if current.as_ref() == Some(&canonical) {
                    return Ok(canonical);
                }
                if std::fs::read_dir(&target)
                    .map_err(save_error)?
                    .next()
                    .transpose()
                    .map_err(save_error)?
                    .is_none()
                {
                    return Ok(target);
                }
            }
            Ok(_) => {}
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                std::fs::create_dir(&target).map_err(save_error)?;
                return Ok(target);
            }
            Err(error) => return Err(save_error(error)),
        }
        Err(agent::invalid(format!(
            "Choose a new or empty folder, or the open project's own folder: {}",
            target.display(),
        )))
    }

    /// Opens `path` (a folder bundle or an archive) as the project; the one load
    /// path, for the command line and the Open command.
    pub fn open_path(&mut self, path: &Path) -> Result<(), String> {
        self.audio.transport().stop();
        let opened = Session::open(path)?;
        self.adopt_opened(opened, Some(path))
    }

    /// `opened`, read from a project on disk or a state of one, takes the open project's place;
    /// `path` is where the project itself is.
    pub(crate) fn adopt_opened(
        &mut self,
        mut opened: Session,
        path: Option<&Path>,
    ) -> Result<(), String> {
        // Before the first build: the frozen tracks it keeps and the stretch renders a folder
        // bundle cached (C++ `restoreFrozenTracks`, `ProjectBundleRenders`; an archive never holds
        // them), so nothing is rendered again.
        zonus_engine::freeze_store::restore_frozen_tracks(&mut opened.project);
        if let Some(path) = path.filter(|p| p.is_dir()) {
            stretch_renders::read(
                path,
                &mut self.audio.handle.stretch_cache(),
                self.audio.rate(),
            );
        }
        self.invalidate_tempo_detection();
        let old = std::mem::replace(&mut self.session, opened);
        self.fx.freeze.parked.clear();
        self.spectral_project_changed();
        let adopted = self.adopt_engine();
        self.session.settle_opened();
        self.agent_project_changed();
        self.recovery_closed();
        // Only now: the engine has let go of the old project's tracks.
        drop(old);
        adopted
    }

    /// `path` opened as the project the person asked for: shown, and first in Open Recent; an
    /// alert when it does not open.
    fn open_and_show(&mut self, host: &mut dyn Host, path: &Path) {
        match self.open_path(path) {
            Ok(()) => {
                self.remember_project(path);
                self.after_open(host);
            }
            Err(e) => self.alert(host, AlertLevel::Warning, "Open failed", &e),
        }
    }

    /// `path` is the project now (opened or saved): first in Open Recent, kept in `ui.json`.
    pub(crate) fn remember_project(&mut self, path: &Path) {
        let dir = self.model.dir.clone();
        let p = path.to_string_lossy();
        if let Err(e) = recent_projects::remember(&mut self.model.settings, dir.as_deref(), &p) {
            eprintln!("zonus: the recent projects were not saved: {e}");
        }
    }

    /// File > Open Recent: a project opened (after Save changes?), or one that has moved offered
    /// for removal rather than left as a dead row; or the list cleared.
    pub(crate) fn recent_choice(&mut self, host: &mut dyn Host, choice: RecentChoice) {
        let dir = self.model.dir.clone();
        let path = match choice {
            RecentChoice::Clear => {
                if let Err(e) = recent_projects::clear(&mut self.model.settings, dir.as_deref()) {
                    eprintln!("zonus: the recent projects were not saved: {e}");
                }
                return;
            }
            RecentChoice::Open(i) => match self.model.settings.recent_projects.get(i) {
                Some(p) => PathBuf::from(p),
                None => return,
            },
        };
        if !path.exists() {
            let alert = Alert::new(
                AlertLevel::Warning,
                "Project not found",
                format!("{}\n\nRemove it from the recent list?", path.display()),
            )
            .button("Remove")
            .button("Keep");
            self.ask_then(host, alert, move |app, _, answer| {
                if answer == Some(0) {
                    let p = path.to_string_lossy();
                    let st = &mut app.model.settings;
                    if let Err(e) = recent_projects::forget(st, dir.as_deref(), &p) {
                        eprintln!("zonus: the recent projects were not saved: {e}");
                    }
                }
            });
            return;
        }
        self.confirm_save_then(host, move |app, host| app.open_and_show(host, &path));
    }

    /// What follows an open the person asked for: the title, the readouts, and the files missing.
    pub(crate) fn after_open(&mut self, host: &mut dyn Host) {
        // The selection, the zoom and mono waveforms as the project kept them (lane I).
        view_persist::restore_view_state(&self.session.project, &mut self.view);
        self.show_title(host);
        self.refresh_arrangement(host.ui());
        self.refresh_readouts(host.ui());
        let name = self.session.name();
        self.status(host.ui(), &format!("Opened {name}"));
        self.report_missing(host);
    }

    /// `session` becomes the open project.
    pub(crate) fn adopt(&mut self, host: &mut dyn Host, session: Session) {
        self.invalidate_tempo_detection();
        let old = std::mem::replace(&mut self.session, session);
        self.fx.freeze.parked.clear();
        self.spectral_project_changed();
        if let Err(e) = self.adopt_engine() {
            self.status(host.ui(), &e);
        }
        self.session.settle_opened();
        self.agent_project_changed();
        self.recovery_closed();
        drop(old);
        self.after_open(host);
    }

    /// The open project handed to the engine: its tracks and maps, its loop and punch regions on
    /// the transport, its busses merged into this machine's (in memory: the settings are read
    /// only) and the master routed to its bus (C++ `adoptCurrentProjectGraph`).
    pub(crate) fn adopt_engine(&mut self) -> Result<(), String> {
        merge_project_busses_into_settings(&self.session.project, &mut self.audio_settings);
        // The bus names bound to this machine's channels, before the build resolves them (lane I).
        self.publish_bus_routing();
        // The click as the user set it, this project's overrides on top (lane I).
        self.apply_metronome();
        // The MIDI control surface's claims on the sources there are; the Project Settings window
        // shown again when the loop is next idle (lane I).
        self.publish_surface_claims();
        self.settings_ui.project.stale = true;
        let s = &mut self.session;
        s.content_end = self.audio.load(&mut s.project)?;
        s.restore_regions(self.audio.transport());
        let outputs = master_output_channels(&s.project, &self.audio_settings);
        self.audio.handle.live().set_master_outputs(&outputs);
        // The new tracks' parameters told which have a device window open.
        self.publish_open_editors();
        Ok(())
    }

    /// Once a frame (C++ `pumpStretchRendering` on the frame timer): the clips nearest the playhead
    /// handed to the stretch worker, and the project rebuilt when renders landed. When to look
    /// again: soon while renders are waiting.
    pub(crate) fn pump_stretches(&mut self, now: Instant) -> Option<Instant> {
        let playhead = self.audio.transport().position();
        if self.audio.pump_stretches(&self.session.project, playhead) > 0
            && let Err(e) = self.adopt_engine()
        {
            eprintln!("zonus: {e}");
        }
        (self.audio.handle.stretches_pending() > 0).then_some(now + STRETCH_POLL)
    }

    /// What an opened project lacks, said: its audio, then its devices (C++ chains the two).
    pub(crate) fn report_missing(&mut self, host: &mut dyn Host) {
        self.report_missing_media(host, |app, host| app.report_missing_devices(host));
    }

    fn alert(&self, host: &mut dyn Host, level: AlertLevel, title: &str, text: &str) {
        if let Some(w) = self.main_window() {
            host.alert(w, &Alert::new(level, title, text));
        }
    }

    /// Save: to the path this app saved to, else through Save As. True when it was saved.
    fn save(&mut self, host: &mut dyn Host) -> bool {
        match self.session.save_path().cloned() {
            Some((path, kind)) => self.write(host, &path, kind),
            None => self.save_as(host, ProjectKind::Folder),
        }
    }

    /// Asks where, then writes there.
    fn save_as(&mut self, host: &mut dyn Host, kind: ProjectKind) -> bool {
        match self.ask_save_path(host, kind) {
            Some(path) => self.write(host, &path, kind),
            None => false,
        }
    }

    /// Where Save As writes, asked; None when cancelled.
    fn ask_save_path(&mut self, host: &mut dyn Host, kind: ProjectKind) -> Option<PathBuf> {
        let w = self.main_window()?;
        let (title, ext) = match kind {
            ProjectKind::Archive => ("Save project as archive...", "zonus"),
            _ => ("Save project as...", "zproj"),
        };
        let name = self.session.name();
        let mut dialog = FileDialog::new()
            .title(title)
            .filter("Zonus project", &[ext]);
        // Beside the project as it lives now: where it was saved, else where it was opened.
        let at = (self.session.save_path().map(|(p, _)| p.as_path()))
            .or(self.session.opened_from())
            .and_then(Path::parent);
        if let Some(dir) = at {
            dialog = dialog.directory(dir);
        }
        dialog = dialog.file_name(format!("{name}.{ext}"));
        let mut path = host.save_file(w, &dialog)?;
        if kind == ProjectKind::Archive {
            path = with_extension(path, ext);
        }
        Some(path)
    }

    pub(crate) fn write(&mut self, host: &mut dyn Host, path: &Path, kind: ProjectKind) -> bool {
        self.finish_save_ahead(host);
        match self.write_project(host, path, kind) {
            Ok(()) => true,
            Err(error) => {
                self.alert(host, AlertLevel::Warning, "Save failed", &error);
                false
            }
        }
    }

    pub(super) fn write_project(
        &mut self,
        host: &mut dyn Host,
        path: &Path,
        kind: ProjectKind,
    ) -> Result<(), String> {
        if self
            .import
            .as_ref()
            .is_some_and(super::import::ImportJob::is_agent_import)
        {
            return Err("Wait for the audio import to finish before saving.".into());
        }
        let rate = self.audio.rate();
        // The selection, the zoom and the busses into the project first: the save takes its
        // saved revision after them, so they leave nothing unsaved (lane I, C++
        // `persistViewStateIntoProject`).
        view_persist::persist_view_state(
            &mut self.session.project,
            &self.view,
            &self.audio_settings,
        );
        // An archive is written through its working dir, a fresh one when it has none yet.
        let folder = match kind {
            ProjectKind::Archive => self.session.working_dir().map(Path::to_path_buf),
            _ => Some(path.to_path_buf()),
        };
        self.guard_recoverable_media(folder.as_deref());
        self.session.save(path, kind, rate)?;
        self.recovery_saved();
        // Derived data, never failing the save; only a folder keeps it (C++ `saveFolder`,
        // and `saveArchive` leaves `renders/` out of the zip).
        if kind == ProjectKind::Folder {
            let caching = self.session.project.is_caching_stretch_renders();
            let cache = self.audio.handle.stretch_cache();
            stretch_renders::write(path, &cache, caching);
        }
        self.spectral_saved();
        self.remember_project(path);
        self.show_title(host);
        let name = self.session.name();
        self.status(host.ui(), &format!("Saved {name}"));
        Ok(())
    }

    /// "Save changes?" while there are unsaved ones: Save (Save As for a project never saved
    /// here), Don't Save, or Cancel; `then` goes on after Save or Don't Save, at once when nothing
    /// is unsaved (C++ `confirmSaveIfModified`). Asked in the app's own dialog, so `then` runs when
    /// the answer comes.
    pub(crate) fn confirm_save_then(
        &mut self,
        host: &mut dyn Host,
        then: impl FnOnce(&mut ZonusApp, &mut dyn Host) + 'static,
    ) {
        // A fader still on its pause is a mix position the project would lose (lane I).
        self.flush_surface_commits(host.ui(), std::time::Instant::now(), true);
        if !self.session.is_dirty() || self.main_window().is_none() {
            return then(self, host);
        }
        let alert = Alert::new(
            AlertLevel::Warning,
            "Save changes?",
            format!(
                "\"{}\" has unsaved changes. Save them first?",
                self.session.name()
            ),
        )
        .button("Save")
        .button("Don't Save")
        .button("Cancel");
        self.ask_then(host, alert, |app, host, answer| match answer {
            Some(0) if app.save(host) => then(app, host),
            Some(1) => then(app, host),
            _ => {}
        });
    }
}

fn with_extension(path: PathBuf, ext: &str) -> PathBuf {
    if path.extension().is_some_and(|e| e == ext) {
        path
    } else {
        path.with_extension(ext)
    }
}
