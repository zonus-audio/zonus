//! States of unsaved projects kept on disk while they are edited, so a crash, a hang or a killed
//! app costs seconds of work and not all of it since the last save (docs/crash-recovery-design.md).
//!
//! `<settings>/Recovery/<entry>/<unix milliseconds>/` holds one state: the manifest and undo history
//! of a folder bundle, and `state.json`, which says where the project's media, peaks and freezes
//! are. **Media is named, never copied**: it already lives in the bundle, the archive's working dir
//! or the scratch folder, and those are kept while a state names them ([`folders_in_use`]).
//!
//! An entry is one project open in one run of the app. The app holds the entry's `lock` as long as it
//! runs, and the system lets go of it however the app ends, so an entry whose lock is free is one the
//! app did not close itself.

use std::fs::File;
use std::io::Write as _;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use zonus_box::{GraphSnapshot, Object, Value, json};

use crate::bundle::{self, BundleError, io_err};
use crate::project::Project;

const STATE_FILE: &str = "state.json";
const MANIFEST: &str = "project.json";
const LOCK_FILE: &str = "lock";
const OFFERED_FILE: &str = "offered";
const FORMAT: &str = "zonus-recovery";
const VERSION: i32 = 2;

/// How many states an entry keeps: the last one, and earlier ones to go back to when the last is
/// itself what brings the app down.
const MAX_STATES: usize = 5;
/// The least time between two of the earlier ones.
const STATE_SPACING_MS: i64 = 5 * 60 * 1000;

/// Where a project's parts are, beside its graph.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct StateInfo {
    pub name: String,
    /// Where it was opened from or saved to; None for one never saved.
    pub path: Option<PathBuf>,
    /// Which container `path` is, as the app names it.
    pub kind: String,
    pub media_dir: Option<PathBuf>,
    pub peaks_dir: Option<PathBuf>,
    pub freeze_dir: Option<PathBuf>,
    /// An open archive's unpacked folder.
    pub working_dir: Option<PathBuf>,
}

impl StateInfo {
    fn to_value(&self) -> Value {
        let mut o = Object::new()
            .with("format", FORMAT)
            .with("version", VERSION)
            .with("name", self.name.as_str())
            .with("kind", self.kind.as_str());
        for (key, path) in [
            ("path", &self.path),
            ("mediaDir", &self.media_dir),
            ("peaksDir", &self.peaks_dir),
            ("freezeDir", &self.freeze_dir),
            ("workingDir", &self.working_dir),
        ] {
            if let Some(p) = path {
                o = o.with(key, p.to_string_lossy().into_owned());
            }
        }
        o.into()
    }

    fn from_value(v: &Value) -> Option<Self> {
        if !crate::preset_file::is_format(v, FORMAT, VERSION) {
            return None;
        }
        let path = |key: &str| {
            Some(v.get(key).to_text())
                .filter(|p| !p.is_empty())
                .map(PathBuf::from)
        };
        Some(Self {
            name: v.get("name").to_text(),
            path: path("path"),
            kind: v.get("kind").to_text(),
            media_dir: path("mediaDir"),
            peaks_dir: path("peaksDir"),
            freeze_dir: path("freezeDir"),
            working_dir: path("workingDir"),
        })
    }
}

/// One state on disk.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct State {
    /// Its folder, inside its entry's.
    pub dir: PathBuf,
    /// When it was written, in milliseconds since 1970.
    pub written_ms: i64,
    pub info: StateInfo,
}

impl State {
    /// The entry it belongs to.
    pub fn entry(&self) -> &Path {
        self.dir.parent().unwrap_or(&self.dir)
    }

    /// Reads the state into `project`, its media and freezes resolved from `info` (its own, unless
    /// an archive had to be unpacked again).
    pub fn load(&self, project: &mut Project, info: &StateInfo) -> Result<(), BundleError> {
        let media = info.media_dir.as_deref().zip(info.peaks_dir.as_deref());
        bundle::read_manifest(
            project,
            &self.dir.join(MANIFEST),
            media,
            info.freeze_dir.as_deref(),
        )
    }

    /// Where its parts are now. An archive's working dir lies in the temp folder, which the system
    /// may have emptied since: the archive is unpacked again then, and the new folder is
    /// `working_dir`.
    pub fn resolve(&self) -> Result<StateInfo, BundleError> {
        let mut info = self.info.clone();
        let gone = info.working_dir.as_ref().filter(|d| !d.is_dir()).cloned();
        let (Some(gone), Some(archive)) = (gone, info.path.clone().filter(|p| p.is_file())) else {
            return Ok(info);
        };
        if !info.media_dir.as_ref().is_some_and(|m| m.starts_with(gone)) {
            return Ok(info);
        }
        let dir = bundle::unpack_archive(&archive)?;
        info.media_dir = Some(bundle::media_dir_in(&dir));
        info.peaks_dir = Some(bundle::peaks_dir_in(&dir));
        info.freeze_dir = Some(bundle::freeze_dir_for(&bundle::manifest_file_for(&dir)));
        info.working_dir = Some(dir);
        Ok(info)
    }

    /// Whether the project at its path was written after this state was.
    pub fn is_older_than_its_project(&self) -> bool {
        let Some(path) = &self.info.path else {
            return false;
        };
        let file = if path.is_dir() {
            bundle::manifest_file_for(path)
        } else {
            path.clone()
        };
        (std::fs::metadata(file).and_then(|m| m.modified()))
            .is_ok_and(|at| unix_ms(at) > self.written_ms)
    }
}

pub fn unix_ms(at: SystemTime) -> i64 {
    at.duration_since(UNIX_EPOCH)
        .map_or(0, |d| i64::try_from(d.as_millis()).unwrap_or(i64::MAX))
}

/// Where the entries are, in the settings folder rather than the temp one: this is the one copy of
/// work nobody saved.
pub fn root_in(settings: &Path) -> PathBuf {
    settings.join("Recovery")
}

/// An entry being written by this run of the app; its lock is let go when it is dropped.
#[derive(Debug)]
pub struct Entry {
    dir: PathBuf,
    _lock: File,
}

impl Entry {
    pub fn create(dir: &Path) -> Result<Self, BundleError> {
        std::fs::create_dir_all(dir).map_err(io_err(dir))?;
        let path = dir.join(LOCK_FILE);
        let lock = File::create(&path).map_err(io_err(&path))?;
        // A file system without locks still keeps the states; a second copy of the app may offer
        // them while this one runs.
        let _ = lock.try_lock();
        Ok(Self {
            dir: dir.to_path_buf(),
            _lock: lock,
        })
    }

    /// Writes one state and drops the ones it makes unnecessary. All of it or nothing: it is put
    /// together under another name first, so an app that dies here leaves the state before.
    pub fn write(
        &self,
        info: &StateInfo,
        snapshot: &GraphSnapshot,
        sample_rate: f64,
        now_ms: i64,
    ) -> Result<(), BundleError> {
        let kept = state_dirs(&self.dir);
        let at = now_ms.max(kept.last().map_or(0, |(ms, _)| ms + 1));
        let making = self.dir.join("writing");
        bundle::remove_tree(&making);
        std::fs::create_dir_all(&making).map_err(io_err(&making))?;
        let manifest = bundle::manifest_value(sample_rate, snapshot.graph().clone());
        write_synced(&making.join(MANIFEST), &manifest)?;
        if let Some(history) = snapshot.history_to_value() {
            let file = bundle::history_file_for(&making.join(MANIFEST));
            write_synced(&file, &history)?;
        }
        write_synced(&making.join(STATE_FILE), &info.to_value())?;
        let dir = self.dir.join(format!("{at:015}"));
        std::fs::rename(&making, &dir).map_err(io_err(&dir))?;
        for dir in superseded(&kept) {
            bundle::remove_tree(dir);
        }
        Ok(())
    }

    /// The project was saved or let go: nothing to recover.
    pub fn remove(self) {
        let dir = self.dir.clone();
        // The lock first: Windows deletes no open file.
        drop(self);
        bundle::remove_tree(&dir);
    }
}

fn write_synced(path: &Path, value: &Value) -> Result<(), BundleError> {
    if !json::fits_depth(value, 0) {
        return Err(BundleError::TooDeep);
    }
    let text = json::to_string(value, json::Spacing::Pretty);
    let mut file = File::create(path).map_err(io_err(path))?;
    file.write_all(text.as_bytes()).map_err(io_err(path))?;
    file.sync_all().map_err(io_err(path))
}

/// An entry's states, oldest first.
fn state_dirs(entry: &Path) -> Vec<(i64, PathBuf)> {
    let mut dirs: Vec<(i64, PathBuf)> = std::fs::read_dir(entry)
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|e| Some((e.file_name().to_str()?.parse().ok()?, e.path())))
        .collect();
    dirs.sort();
    dirs
}

/// Which of `kept` (oldest first) go once a newer state is written: the last, when it is close to
/// the one before it, and the oldest beyond the number kept.
fn superseded(kept: &[(i64, PathBuf)]) -> Vec<&PathBuf> {
    let mut stay: Vec<&(i64, PathBuf)> = kept.iter().collect();
    let mut go = Vec::new();
    if let [.., before, last] = stay[..]
        && last.0 - before.0 < STATE_SPACING_MS
    {
        go.push(&last.1);
        stay.pop();
    }
    let extra = (stay.len() + 1).saturating_sub(MAX_STATES);
    go.extend(stay.iter().take(extra).map(|s| &s.1));
    go
}

fn entries(root: &Path) -> Vec<PathBuf> {
    std::fs::read_dir(root)
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.is_dir())
        .collect()
}

fn states_of(entry: &Path) -> Vec<State> {
    state_dirs(entry)
        .into_iter()
        .filter_map(|(written_ms, dir)| {
            let text = std::fs::read_to_string(dir.join(STATE_FILE)).ok()?;
            let info = StateInfo::from_value(&json::parse_or_void(&text))?;
            Some(State {
                dir,
                written_ms,
                info,
            })
        })
        .collect()
}

/// Whether a running app holds the entry.
fn is_held(entry: &Path) -> bool {
    File::open(entry.join(LOCK_FILE))
        .is_ok_and(|f| matches!(f.try_lock(), Err(std::fs::TryLockError::WouldBlock)))
}

/// What can be recovered: the states of every entry no running app holds, newest first.
pub fn recoverable(root: &Path) -> Vec<State> {
    let mut states: Vec<State> = entries(root)
        .iter()
        .filter(|e| !is_held(e))
        .flat_map(|e| states_of(e))
        .collect();
    states.sort_by_key(|s| std::cmp::Reverse(s.written_ms));
    states
}

/// The media and working folders the states name, a running app's too, but for the entry `except`.
pub fn folders_in_use(root: &Path, except: Option<&Path>) -> Vec<PathBuf> {
    entries(root)
        .iter()
        .filter(|e| Some(e.as_path()) != except)
        .flat_map(|e| states_of(e))
        .flat_map(|s| [s.info.media_dir, s.info.working_dir])
        .flatten()
        .collect()
}

/// `state` was saved as a project: it and the entry's earlier ones go. Later ones stay, holding work
/// the save does not.
pub fn remove_up_to(state: &State) {
    let entry = state.entry();
    let (go, stay): (Vec<_>, Vec<_>) = state_dirs(entry)
        .into_iter()
        .partition(|(ms, _)| *ms <= state.written_ms);
    if stay.is_empty() {
        return bundle::remove_tree(entry);
    }
    for (_, dir) in go {
        bundle::remove_tree(&dir);
    }
}

/// Whether the entry has been offered to the person since the crash, and that it has now.
pub fn was_offered(entry: &Path) -> bool {
    entry.join(OFFERED_FILE).exists()
}

pub fn set_offered(entry: &Path) {
    let _ = File::create(entry.join(OFFERED_FILE));
}

/// Throws an entry away with all its states.
pub fn remove_entry(entry: &Path) {
    bundle::remove_tree(entry);
}

/// Entries with nothing in them (an app that died before its first state) taken away.
pub fn remove_empty_entries(root: &Path) {
    for e in entries(root) {
        if state_dirs(&e).is_empty() && !is_held(&e) {
            bundle::remove_tree(&e);
        }
    }
}
