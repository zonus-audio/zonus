//! Where a project that has no folder yet puts imported media (the C++ `ScratchMedia.h`): a
//! temporary folder laid out like a bundle (`media/`, `peaks/`), which the first save adopts.
//! Temp rather than application data: imports can be tens of gigabytes, and every file in it was
//! copied or converted from one of the user's own.

use std::path::PathBuf;

use zonus_box::Uuid;

/// `<temp>/Zonus/Rust/UnsavedMedia` (`bundle::app_temp_dir` says why not C++'s folder).
pub fn root() -> PathBuf {
    crate::bundle::app_temp_dir().join("UnsavedMedia")
}

/// One project's scratch folder, named by its id in the dashed form; not created here.
pub fn dir_for(project_id: Uuid) -> PathBuf {
    root().join(project_id.hyphenated().to_string())
}

/// Drops one project's scratch media: when it is replaced, or the app closes (not after a save:
/// the live clips go on streaming from these files until reopened).
pub fn discard(project_id: Uuid) {
    let dir = dir_for(project_id);
    if dir.is_dir() {
        let _ = std::fs::remove_dir_all(dir);
    }
}
