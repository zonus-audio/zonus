//! The project the app has open (the model half of the C++ `MainComponentProject`): where it came
//! from, where Save writes, what the window's title says, and the loop and punch regions carried
//! between the project and the transport.
//!
//! Save writes the project where it was opened from, as C++ does (the person's call of
//! 2026-10-25, ending the rule of 2026-10-20 that sent every first Save to another path): a folder
//! bundle or an archive.

use std::path::{Path, PathBuf};

use zonus_box::HistoryMark;
use zonus_engine::transport::Transport;
use zonus_model::bundle;
use zonus_model::project::Project;
use zonus_model::recovery::{State, StateInfo};

/// The two containers a project lives in.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ProjectKind {
    /// A `<name>.zproj` folder bundle.
    Folder,
    /// A `.zonus` zip of the same layout.
    Archive,
}

impl ProjectKind {
    /// What `path` is, from the file system and its extension (as C++ `openProjectFile` decides).
    pub fn of(path: &Path) -> Self {
        if !path.is_dir() && path.extension().is_some_and(|e| e == "zonus") {
            Self::Archive
        } else {
            Self::Folder
        }
    }

    /// Its name in a state kept for recovery.
    fn key(self) -> &'static str {
        match self {
            Self::Folder => "folder",
            Self::Archive => "archive",
        }
    }

    fn from_key(key: &str) -> Self {
        match key {
            "archive" => Self::Archive,
            _ => Self::Folder,
        }
    }
}

/// Where a session's changes are: equal marks, the same document.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ChangeMark {
    history: HistoryMark,
    view: u64,
}

pub struct Session {
    pub project: Project,
    /// Where Save writes: where it was opened from or last saved to. None for a new project,
    /// whose first Save asks.
    file: Option<(PathBuf, ProjectKind)>,
    /// The path it was opened from.
    opened_from: Option<PathBuf>,
    /// An archive's unpacked folder, where the project lives until it is zipped again; removed
    /// with the session.
    working_dir: Option<PathBuf>,
    /// The working dir outlives the session: a state kept for recovery needs it.
    keep_working_dir: bool,
    dirty: bool,
    /// The undo history where it was opened or last saved: any edit since moves it (an undo too,
    /// as C++ counts an undo as a change).
    saved: HistoryMark,
    /// The view properties' revision there (`BoxGraph::view_revision`): a view change since is
    /// unsaved too.
    saved_view: u64,
    /// Where the content ends, in samples, as the engine last measured it.
    pub content_end: i64,
}

/// The project a pick from Open names: a folder bundle or an archive as picked,
/// and a folder bundle's own manifest (`<name>.zproj/project.json`) as its bundle -- what a file
/// chooser that cannot pick a folder (Linux, Windows) can offer for one.
pub fn project_to_open(picked: &Path) -> PathBuf {
    let in_bundle = picked
        .parent()
        .filter(|dir| picked == bundle::manifest_file_for(dir))
        .filter(|dir| dir.extension().is_some_and(|e| e == "zproj"));
    in_bundle.map_or_else(|| picked.to_path_buf(), Path::to_path_buf)
}

impl Session {
    /// A fresh "Untitled" project with its master track (C++ `handleNewProject`).
    pub fn untitled(sample_rate: f64, record_bit_depth: i32) -> Self {
        let mut project = Project::new();
        project.set_fader_range(Some(crate::strip_math::fader_axis()));
        project.set_sample_rate(sample_rate);
        project.set_record_bit_depth(record_bit_depth);
        project.ensure_master_track();
        project.graph_mut().clear_history();
        let saved = project.graph().history_mark();
        let saved_view = project.graph().view_revision();
        Self {
            project,
            file: None,
            opened_from: None,
            working_dir: None,
            keep_working_dir: false,
            dirty: false,
            saved,
            saved_view,
            content_end: 0,
        }
    }

    /// A project another DAW's session was imported into (File > Import REAPER Project...): new
    /// and never saved, so it is unsaved and the first Save asks where it lives -- nothing is
    /// written near the project it came from (C++ `importReaperProjectFile`).
    pub fn imported(mut project: Project) -> Self {
        project.set_fader_range(Some(crate::strip_math::fader_axis()));
        project.ensure_master_track();
        let saved = project.graph().history_mark();
        let saved_view = project.graph().view_revision();
        Self {
            project,
            file: None,
            opened_from: None,
            working_dir: None,
            keep_working_dir: false,
            dirty: true,
            saved,
            saved_view,
            content_end: 0,
        }
    }

    /// The project at `path` (a folder bundle or an archive); the message says which file failed and why.
    pub fn open(path: &Path) -> Result<Self, String> {
        let mut project = Project::new();
        project.set_fader_range(Some(crate::strip_math::fader_axis()));
        let working_dir =
            bundle::load_any(&mut project, path).map_err(|e| format!("{}: {e}", path.display()))?;
        project.ensure_master_track();
        let saved = project.graph().history_mark();
        let saved_view = project.graph().view_revision();
        let kind = ProjectKind::of(path);
        Ok(Self {
            project,
            file: Some((path.to_path_buf(), kind)),
            opened_from: Some(path.to_path_buf()),
            working_dir,
            keep_working_dir: false,
            dirty: false,
            saved,
            saved_view,
            content_end: 0,
        })
    }

    /// The project as the state `state` kept it before the app went down. Unsaved: Save writes it
    /// where it was, or asks when the project there has been written since the state was.
    pub fn recover(state: &State) -> Result<Self, String> {
        let name = state.info.name.clone();
        let failed = |e: bundle::BundleError| format!("{name}: {e}");
        let info = state.resolve().map_err(failed)?;
        let mut project = Project::new();
        project.set_fader_range(Some(crate::strip_math::fader_axis()));
        state.load(&mut project, &info).map_err(failed)?;
        project.ensure_master_track();
        let kind = ProjectKind::from_key(&info.kind);
        let saved = project.graph().history_mark();
        let saved_view = project.graph().view_revision();
        let writable = !state.is_older_than_its_project();
        Ok(Self {
            project,
            file: info.path.clone().filter(|_| writable).map(|p| (p, kind)),
            opened_from: info.path,
            // One unpacked again is this session's own.
            keep_working_dir: info.working_dir == state.info.working_dir,
            working_dir: info.working_dir,
            dirty: true,
            saved,
            saved_view,
            content_end: 0,
        })
    }

    /// Where the project's parts are, for a state kept for recovery.
    pub fn recovery_info(&self) -> StateInfo {
        let path = (self.file.as_ref().map(|(p, _)| p)).or(self.opened_from.as_ref());
        let kind = match (&self.file, &self.opened_from) {
            (Some((_, kind)), _) => *kind,
            (None, Some(from)) => ProjectKind::of(from),
            (None, None) => ProjectKind::Folder,
        };
        let p = &self.project;
        StateInfo {
            name: self.name(),
            path: path.cloned(),
            kind: kind.key().into(),
            media_dir: p.media_dir().map(Path::to_path_buf),
            peaks_dir: p.peaks_dir().map(Path::to_path_buf),
            freeze_dir: p.freeze_dir().map(Path::to_path_buf),
            working_dir: self.working_dir.clone(),
        }
    }

    pub fn change_mark(&self) -> ChangeMark {
        let g = self.project.graph();
        ChangeMark {
            history: g.history_mark(),
            view: g.view_revision(),
        }
    }

    /// An archive's unpacked folder, while one is open.
    pub fn working_dir(&self) -> Option<&Path> {
        self.working_dir.as_deref()
    }

    /// Whether the working dir stays when the session goes.
    pub fn keep_working_dir(&mut self, keep: bool) {
        self.keep_working_dir = keep;
    }

    /// The path the project came from, if it was opened.
    pub fn opened_from(&self) -> Option<&Path> {
        self.opened_from.as_deref()
    }

    /// The path Save writes to; None asks for one (Save As).
    pub fn save_path(&self) -> Option<&(PathBuf, ProjectKind)> {
        self.file.as_ref()
    }

    /// Its name: the file it was saved to or opened from, without the extension; "Untitled".
    pub fn name(&self) -> String {
        self.file
            .as_ref()
            .map(|(p, _)| p.as_path())
            .or(self.opened_from.as_deref())
            .and_then(|p| p.file_stem())
            .map_or_else(|| "Untitled".into(), |s| s.to_string_lossy().into_owned())
    }

    /// "• Song  —  Zonus", the dot only while there are unsaved changes (C++ `updateWindowTitle`).
    pub fn title(&self) -> String {
        let dot = if self.is_dirty() { "\u{2022} " } else { "" };
        format!("{dot}{}  \u{2014}  Zonus", self.name())
    }

    /// Changed since it was opened or saved: an edit in its history, a view property changed (the
    /// loop region, a lane's height, a plug-in's state: C++ `viewChangeWatch`), or one marked by
    /// hand.
    pub fn is_dirty(&self) -> bool {
        let g = self.project.graph();
        self.dirty || g.history_mark() != self.saved || g.view_revision() != self.saved_view
    }

    /// The repairs made while opening (a freeze with no render undone, the media relinked) are
    /// part of what was opened, not changes since: called once the opened project is adopted.
    pub fn settle_opened(&mut self) {
        self.saved_view = self.project.graph().view_revision();
    }

    pub fn mark_dirty(&mut self) {
        self.dirty = true;
    }

    /// Writes the project to `path` as `kind` at `sample_rate`; Save then writes there.
    pub fn save(&mut self, path: &Path, kind: ProjectKind, sample_rate: f64) -> Result<(), String> {
        let failed = |e: bundle::BundleError| format!("{}: {e}", path.display());
        match kind {
            ProjectKind::Folder => {
                bundle::save_folder(&mut self.project, sample_rate, path).map_err(failed)?
            }
            ProjectKind::Archive => {
                // The open archive's working folder again, else a fresh one (C++
                // `handleSaveProjectAsArchive`).
                let dir = match &self.working_dir {
                    Some(d) => d.clone(),
                    None => {
                        let d = bundle::create_temp_working_dir().map_err(failed)?;
                        self.working_dir = Some(d.clone());
                        d
                    }
                };
                bundle::save_archive(&mut self.project, sample_rate, path, &dir).map_err(failed)?
            }
        }
        self.file = Some((path.to_path_buf(), kind));
        self.dirty = false;
        self.saved = self.project.graph().history_mark();
        // After the write: the plug-in states it snapshot are what was saved.
        self.saved_view = self.project.graph().view_revision();
        Ok(())
    }

    /// The project's loop and punch regions onto the transport (C++ `adoptCurrentProjectGraph`).
    pub fn restore_regions(&self, t: &Transport) {
        let (start, end, on) = self.project.view_loop_region();
        t.set_loop(start, end);
        t.set_loop_enabled(on);
        let (punch_in, punch_out, on) = self.project.view_punch_region();
        t.set_punch(punch_in, punch_out);
        t.set_punch_enabled(on);
    }

    /// The transport's loop and punch regions into the project, which keeps them (C++
    /// `notifyPunchLoopRegionChanged`).
    pub fn store_regions(&mut self, t: &Transport) {
        self.project
            .set_view_loop_region(t.loop_start(), t.loop_end(), t.is_loop_enabled());
        self.project
            .set_view_punch_region(t.punch_in(), t.punch_out(), t.is_punch_enabled());
    }
}

impl Drop for Session {
    fn drop(&mut self) {
        if let Some(dir) = self.working_dir.take().filter(|_| !self.keep_working_dir) {
            let _ = std::fs::remove_dir_all(dir);
        }
    }
}
