//! THE READ PATH: a bundle on disk back into an open project.
//!
//! What it must never do is drop something quietly. A project that arrives incomplete says so (its
//! missing media), so the save that follows does not sweep against a short list.

use std::path::{Path, PathBuf};

use zonus_box::{Value, json};

use super::{
    BundleError, FORMAT, FORMAT_VERSION, io_err, manifest_file_for, media_dir_in, peaks_dir_in,
};
use crate::project::Project;

/// Whether this build reads a manifest that says this about itself; asked before its graph is
/// looked at. Reading the parts of a newer one we recognise would open a project missing whatever
/// that version added, and the next save would write the loss back over the file.
fn check_format(root: &Value) -> Result<(), BundleError> {
    let version = match root.get("formatVersion") {
        Value::Int(v) => Some(*v),
        _ => None,
    };
    let name = root.get("format").to_text();
    match version {
        Some(v) if v > i64::from(FORMAT_VERSION) => Err(BundleError::NewerFormat {
            file: i32::try_from(v).unwrap_or(i32::MAX),
            reads: FORMAT_VERSION,
        }),
        Some(v) if v == i64::from(FORMAT_VERSION) && name == FORMAT => Ok(()),
        // The names before version 4 carried a number of their own.
        _ if name.starts_with(FORMAT) => Err(BundleError::OlderFormat {
            file: version.and_then(|v| i32::try_from(v).ok()),
        }),
        _ => Err(BundleError::BadJson),
    }
}

fn read_bundle(
    project: &mut Project,
    manifest: &Path,
    media_dir: &Path,
    peaks_dir: &Path,
) -> Result<(), BundleError> {
    let freeze_dir = super::freeze_dir_for(manifest);
    read_manifest(
        project,
        manifest,
        Some((media_dir, peaks_dir)),
        Some(&freeze_dir),
    )
}

/// The manifest and its history into `project`, whose media and freezes live in the folders given
/// (None: a project that has no such folder yet).
pub(crate) fn read_manifest(
    project: &mut Project,
    manifest: &Path,
    media_and_peaks: Option<(&Path, &Path)>,
    freeze_dir: Option<&Path>,
) -> Result<(), BundleError> {
    if !manifest.is_file() {
        return Err(BundleError::NotFound(manifest.to_path_buf()));
    }
    let text = std::fs::read_to_string(manifest).map_err(io_err(manifest))?;
    let root = json::parse_or_void(&text);
    if !root.is_object() {
        return Err(BundleError::BadJson);
    }
    check_format(&root)?;

    if let Some((media_dir, peaks_dir)) = media_and_peaks {
        project.set_media_folders(media_dir, peaks_dir);
    }
    project.set_freeze_dir(freeze_dir);

    if !project.load_graph_from_value(root.get("graph")) {
        return Err(BundleError::BadGraph);
    }

    // After the graph, because it is only valid against it, and its absence is a normal state: the
    // fingerprint decides.
    project.set_history_refused(false);
    let history_file = super::history_file_for(manifest);
    if history_file.is_file() {
        let text = std::fs::read_to_string(&history_file).map_err(io_err(&history_file))?;
        let taken = project
            .graph_mut()
            .history_from_value(&json::parse_or_void(&text));
        project.set_history_refused(!taken);
    }
    project.recount_missing_media();

    project.take_notifications();
    Ok(())
}

/// Opens a folder bundle.
pub fn load_folder(project: &mut Project, folder: &Path) -> Result<(), BundleError> {
    read_bundle(
        project,
        &manifest_file_for(folder),
        &media_dir_in(folder),
        &peaks_dir_in(folder),
    )
}

/// Opens a `.zonus` archive: unpacked into a fresh working dir, which is returned and from then on
/// is where the project lives until it is saved back into the archive.
pub fn load_archive(project: &mut Project, archive: &Path) -> Result<PathBuf, BundleError> {
    if !archive.is_file() {
        return Err(BundleError::NotFound(archive.to_path_buf()));
    }
    let dir = unpack_archive(archive)?;
    match load_folder(project, &dir) {
        Ok(()) => Ok(dir),
        Err(e) => {
            let _ = std::fs::remove_dir_all(&dir);
            Err(e)
        }
    }
}

/// `archive` unpacked into a fresh working dir, which is returned; nothing is left of one that
/// does not unpack.
pub(crate) fn unpack_archive(archive: &Path) -> Result<PathBuf, BundleError> {
    let dir = super::create_temp_working_dir()?;
    if let Err(e) = unzip(archive, &dir) {
        let _ = std::fs::remove_dir_all(&dir);
        return Err(e);
    }
    Ok(dir)
}

/// Opens whatever `path` is: a folder bundle or a `.zonus` archive. The working
/// folder an archive was unpacked into is returned, for the caller to remove when done.
pub fn load_any(project: &mut Project, path: &Path) -> Result<Option<PathBuf>, BundleError> {
    if path.is_dir() {
        load_folder(project, path).map(|()| None)
    } else if path.extension().is_some_and(|e| e == "zonus") {
        load_archive(project, path).map(Some)
    } else if !path.exists() {
        Err(BundleError::NotFound(path.to_path_buf()))
    } else if path.extension().is_some_and(|e| e == "daw") {
        // The single-file form the project folders replaced.
        Err(BundleError::OlderFormat { file: None })
    } else {
        Err(BundleError::NotAProject(path.to_path_buf()))
    }
}

fn unzip(archive: &Path, into: &Path) -> Result<(), BundleError> {
    let zip_err = |error: zip::result::ZipError| BundleError::Zip {
        path: archive.to_path_buf(),
        error: error.to_string(),
    };
    let file = std::fs::File::open(archive).map_err(io_err(archive))?;
    let mut zip = zip::ZipArchive::new(file).map_err(zip_err)?;
    zip.extract(into).map_err(zip_err)
}
