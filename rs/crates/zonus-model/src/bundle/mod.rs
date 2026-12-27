//! Reading and writing a project on disk (docs/project-format.md).
//!
//! The payload is always the same shape, a JSON manifest (`{format, formatVersion, writtenBy,
//! sampleRate, graph}`) plus the media; only the *container* differs:
//!
//! - **folder** (`.zproj`): `project.json`, `project.history.json`, `media/`, `peaks/`, `freeze/`,
//!   `renders/`. The primary format: plain files, easy to inspect, diff and back up.
//! - **archive** (`.zonus`): a zip of the folder layout, for a project that must be one file. WAVs
//!   are stored (deflate barely helps on dense PCM), the rest deflated. Unpacked once into a temp
//!   working dir that everything reads and writes against; a save re-zips it.
//!
//! P1 holds the document, not the runtime: the stretch-render cache, the freeze store and the RAM
//! media a save writes out are the engine's (P2). A save here keeps every media FILE the graph or
//! its history names, the way C++ treats a streamed source, and leaves `renders/` and `freeze/` as
//! they are.

mod read;
mod write;

use std::fmt;
use std::path::{Path, PathBuf};

pub use read::{load_any, load_archive, load_folder};
pub(crate) use read::{read_manifest, unpack_archive};
pub(crate) use write::manifest_value;
pub use write::{copy_media_ahead, media_to_copy, save_archive, save_folder};

/// What `project.json` calls itself.
pub const FORMAT: &str = "zonus-project";

/// The version this build writes, and the only one it reads. It rises when an older reader would
/// misread or lose something.
pub const FORMAT_VERSION: i32 = 4;

/// The last build that reads what came before the current formats of projects, FX chains, track
/// templates and recovery records.
pub const LAST_READER_OF_OLDER: &str = "Zonus 0.1.0";

/// Why a project did not open or save.
#[derive(Debug)]
pub enum BundleError {
    NotFound(PathBuf),
    BadJson,
    NewerFormat {
        file: i32,
        reads: i32,
    },
    /// From before the format this build reads; `file` is its version, where it says one.
    OlderFormat {
        file: Option<i32>,
    },
    /// Neither a project folder nor an archive.
    NotAProject(PathBuf),
    BadGraph,
    /// Something nests deeper than the format allows; nothing was written.
    TooDeep,
    Io {
        path: PathBuf,
        error: std::io::Error,
    },
    Zip {
        path: PathBuf,
        error: String,
    },
}

impl fmt::Display for BundleError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            BundleError::NotFound(p) => write!(f, "Project file not found: {}", p.display()),
            BundleError::BadJson => f.write_str("Not a valid project (bad JSON)"),
            BundleError::NewerFormat { file, reads } => write!(
                f,
                "This project was saved by a newer version of Zonus (format {file}; this build reads {reads})"
            ),
            BundleError::OlderFormat { file } => {
                f.write_str("This project was saved by an older version of Zonus")?;
                if let Some(v) = file {
                    write!(f, " (format {v}; this build reads {FORMAT_VERSION})")?;
                }
                write!(
                    f,
                    ". The last version that opens it is {LAST_READER_OF_OLDER}"
                )
            }
            BundleError::NotAProject(p) => write!(
                f,
                "Not a Zonus project (a .zproj folder or a .zonus archive): {}",
                p.display()
            ),
            BundleError::BadGraph => f.write_str("Failed to load project graph"),
            BundleError::TooDeep => write!(
                f,
                "This cannot be saved: something in it (FX racks inside racks) is nested more than {} levels deep",
                zonus_box::json::MAX_DEPTH
            ),
            BundleError::Io { path, error } => write!(f, "{}: {error}", path.display()),
            BundleError::Zip { path, error } => write!(f, "{}: {error}", path.display()),
        }
    }
}

impl std::error::Error for BundleError {}

pub(crate) fn io_err(path: &Path) -> impl FnOnce(std::io::Error) -> BundleError + '_ {
    move |error| BundleError::Io {
        path: path.to_path_buf(),
        error,
    }
}

/// The media folder inside a folder bundle, or inside an archive's working dir.
pub fn media_dir_in(bundle_folder: &Path) -> PathBuf {
    bundle_folder.join("media")
}

/// The peak-sidecar folder inside a folder bundle.
pub fn peaks_dir_in(bundle_folder: &Path) -> PathBuf {
    bundle_folder.join("peaks")
}

pub fn manifest_file_for(folder: &Path) -> PathBuf {
    folder.join("project.json")
}

pub fn renders_dir_for(folder: &Path) -> PathBuf {
    folder.join("renders")
}

/// The project's freeze cache, beside the media it was rendered from.
pub fn freeze_dir_for(manifest: &Path) -> PathBuf {
    parent_of(manifest).join("freeze")
}

/// The undo log, beside the manifest.
pub fn history_file_for(manifest: &Path) -> PathBuf {
    parent_of(manifest).join("project.history.json")
}

fn parent_of(p: &Path) -> &Path {
    p.parent().unwrap_or(Path::new("."))
}

/// The Rust app's own temporary folder, `<temp>/Zonus/Rust`. Not C++'s `<temp>/Zonus`: each app
/// clears its folders wholesale at startup (C++ `cleanupStaleWorkingDirs`), and while both are in
/// use side by side, one starting must not delete the archive the other has unpacked or the media
/// it imported into a project not yet saved -- that app's next save would sweep against files that
/// are gone.
pub fn app_temp_dir() -> PathBuf {
    std::env::temp_dir().join("Zonus").join("Rust")
}

/// Where archive working dirs live.
pub fn working_dirs_root() -> PathBuf {
    app_temp_dir().join("OpenProjects")
}

/// A fresh, empty temp directory for an archive project's unpacked working copy.
pub fn create_temp_working_dir() -> Result<PathBuf, BundleError> {
    let dir = working_dirs_root().join(zonus_box::Uuid::new_v4().simple().to_string());
    std::fs::create_dir_all(&dir).map_err(io_err(&dir))?;
    Ok(dir)
}

/// Best-effort cleanup of working dirs orphaned by a crash, and of the scratch media of projects
/// never saved; once at startup (C++ `cleanupStaleWorkingDirs`), for temp folders that would
/// otherwise grow without bound. What a state kept for recovery still needs stays (`keep`,
/// [`crate::recovery::folders_in_use`]): its audio is nowhere else. A second copy of the app started
/// now still loses the first one's folders, as in C++, unless the first has unsaved work kept.
pub fn cleanup_stale_working_dirs(keep: &[PathBuf]) {
    remove_children(&working_dirs_root(), keep);
    remove_children(&crate::scratch_media::root(), keep);
}

/// Every entry of `dir` but those holding (or being) one of `keep`; best effort.
pub(crate) fn remove_children(dir: &Path, keep: &[PathBuf]) {
    for child in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        let child = child.path();
        if !keep.iter().any(|k| k.starts_with(&child)) {
            remove_tree(&child);
        }
    }
}

/// `dir` and all it holds, when it is there; best effort.
pub(crate) fn remove_tree(dir: &Path) {
    if dir.is_dir() {
        let _ = std::fs::remove_dir_all(dir);
    }
}
