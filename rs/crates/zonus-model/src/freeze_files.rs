//! Where a frozen track's audio lives on disk (the path half of the C++ `FreezeStore`; writing and
//! reading the audio is the engine's `freeze_store.rs`).
//!
//! **The path is derived, never stored.** A project that remembered a path to its freeze files
//! would carry a stale absolute path across machines, tidy-ups and renames. So the location is a
//! pure function of two box ids the project already has.
//!
//! **It lives in the project's own bundle** -- `<name>.zproj/freeze/<track box id>.wav` -- because
//! everything a project needs and must keep belongs with the project. **Application data is the
//! fallback, not the home**: a project never saved has no folder, and a freeze must not force a
//! Save As, so it caches under `Zonus/Freeze/<project box id>/` and the first save moves it into
//! the bundle. **It is still a cache**: a missing file is a track that plays live.

use std::path::{Path, PathBuf};

use zonus_box::Uuid;

/// `Zonus/Freeze/<project id>` under the user's application data; not created here.
fn fallback_root(project_id: Uuid) -> PathBuf {
    crate::preset_file::app_data_dir()
        .join("Zonus")
        .join("Freeze")
        .join(project_id.hyphenated().to_string())
}

/// The freeze file of one track: in `bundle_freeze_dir` when the project has one, else the
/// application-data fallback. Neither file nor folder is created here.
pub fn file_for(project_id: Uuid, track: Uuid, bundle_freeze_dir: Option<&Path>) -> PathBuf {
    let name = format!("{}.wav", track.hyphenated());
    match bundle_freeze_dir {
        Some(dir) => dir.join(name),
        None => fallback_root(project_id).join(name),
    }
}

/// Moves whatever the fallback holds for this project into `bundle_freeze_dir`: the first save.
/// MOVED, not copied -- two files claiming one freeze is one of them going stale -- and a file
/// already in the bundle wins, being the one the project has used since it had a folder.
pub fn adopt_into(project_id: Uuid, bundle_freeze_dir: &Path) {
    let from = fallback_root(project_id);
    if !from.is_dir() || std::fs::create_dir_all(bundle_freeze_dir).is_err() {
        return;
    }
    if let Ok(rd) = std::fs::read_dir(&from) {
        for f in rd.filter_map(Result::ok).map(|e| e.path()) {
            let is_wav = f.extension().is_some_and(|e| e.eq_ignore_ascii_case("wav"));
            let Some(name) = f.file_name().filter(|_| f.is_file() && is_wav) else {
                continue;
            };
            let to = bundle_freeze_dir.join(name);
            if !to.exists() && std::fs::rename(&f, &to).is_err() {
                // Another volume: copy, then drop the original.
                if std::fs::copy(&f, &to).is_ok() {
                    let _ = std::fs::remove_file(&f);
                }
            }
        }
    }
    // Whatever is left duplicates what the bundle now holds.
    let _ = std::fs::remove_dir_all(from);
}

/// Throws away every fallback freeze file of a project.
pub fn clear_project(project_id: Uuid) {
    let _ = std::fs::remove_dir_all(fallback_root(project_id));
}
