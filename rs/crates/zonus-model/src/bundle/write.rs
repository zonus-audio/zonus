//! THE WRITE PATH: an open project into a bundle on disk.
//!
//! The dangerous half. A save writes the media and then SWEEPS the folder, keeping only the files
//! something still points at, so every mistake here is a deleted recording rather than a wrong
//! pixel. Three data-loss bugs came out of this sweep in C++; the `incomplete` guard is the scar
//! from one of them.

use std::io::Write as _;
use std::path::{Path, PathBuf};

use zonus_box::{Object, json};

use super::{
    BundleError, FORMAT, FORMAT_VERSION, io_err, manifest_file_for, media_dir_in, peaks_dir_in,
};
use crate::project::Project;

/// `peaks/<name>` with the extension swapped for `.wfc`, as `File::withFileExtension` does it.
fn sidecar_name(media_name: &str) -> String {
    let stem = Path::new(media_name)
        .file_stem()
        .map_or_else(String::new, |s| s.to_string_lossy().into_owned());
    format!("{stem}.wfc")
}

/// Keeps a media FILE in the bundle under `dest`, its media name. When the file is this bundle's
/// own it stays exactly as it is; when it lives somewhere else (Save As, an archive's new working
/// dir) it is copied in under the same name, with its peak sidecar, so every box naming it still
/// names it. False when the file has gone.
fn keep_media(
    file: &Path,
    dest: &Path,
    peaks_dir: &Path,
    written_peaks: &mut Vec<String>,
) -> Result<bool, BundleError> {
    if !file.is_file() {
        return Ok(false);
    }
    let name = dest
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    if needs_copy(file, dest) {
        copy_media_in(file, dest, peaks_dir)?;
    }
    if peaks_dir.join(sidecar_name(&name)).is_file() {
        written_peaks.push(sidecar_name(&name));
    }
    Ok(true)
}

/// Whether `file` must be copied to `dest`: it lives elsewhere, and `dest` is not already a file of
/// its size (an earlier copy, a pre-copy).
fn needs_copy(file: &Path, dest: &Path) -> bool {
    let same_size = |a: &Path, b: &Path| matches!((std::fs::metadata(a), std::fs::metadata(b)), (Ok(x), Ok(y)) if x.len() == y.len());
    file != dest && !(dest.is_file() && same_size(file, dest))
}

/// `file` copied to `dest`, with its peak sidecar from the folder it came out of (media/ and
/// peaks/ are siblings) into `peaks_dir`.
fn copy_media_in(file: &Path, dest: &Path, peaks_dir: &Path) -> Result<(), BundleError> {
    let name = dest
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    if let Some(dir) = dest.parent() {
        std::fs::create_dir_all(dir).map_err(io_err(dir))?;
    }
    let _ = std::fs::remove_file(dest);
    std::fs::copy(file, dest).map_err(io_err(dest))?;
    let src_wfc = file
        .parent()
        .and_then(Path::parent)
        .map(|p| p.join("peaks").join(sidecar_name(&name)));
    if let Some(src_wfc) = src_wfc.filter(|p| p.is_file())
        && std::fs::create_dir_all(peaks_dir).is_ok()
    {
        let dest_wfc = peaks_dir.join(sidecar_name(&name));
        let _ = std::fs::remove_file(&dest_wfc);
        let _ = std::fs::copy(&src_wfc, &dest_wfc);
    }
    Ok(())
}

/// What a save of `project` into the folder bundle `folder` has to copy in: the media the graph
/// and its history name that live elsewhere (Save As, a project never saved), as (from, to) with
/// their sizes. The slow part of a save, which the app runs ahead of it on a thread
/// ([`copy_media_ahead`]); the save itself then finds them in place.
pub fn media_to_copy(project: &Project, folder: &Path) -> Vec<(PathBuf, PathBuf, u64)> {
    let media_dir = super::media_dir_in(folder);
    let source_dir = project.media_dir().map(Path::to_path_buf);
    project
        .referenced_media_names()
        .iter()
        .filter_map(|name| {
            let dest = media_dir.join(name);
            let from = source_dir.as_ref()?.join(name);
            let size = std::fs::metadata(&from).ok()?.len();
            (from.is_file() && needs_copy(&from, &dest)).then_some((from, dest, size))
        })
        .collect()
}

/// The copies [`media_to_copy`] listed made into `folder`, `progress` told the bytes done, 0 to 1.
/// Additive only: what a later save would copy is put in place a little earlier, nothing is
/// removed or written that the save does not write the same.
pub fn copy_media_ahead(
    copies: &[(PathBuf, PathBuf, u64)],
    folder: &Path,
    progress: &mut dyn FnMut(f64),
) -> Result<(), BundleError> {
    let peaks_dir = super::peaks_dir_in(folder);
    let total = copies.iter().map(|c| c.2).sum::<u64>().max(1) as f64;
    let mut done = 0u64;
    for (from, dest, size) in copies {
        copy_media_in(from, dest, &peaks_dir)?;
        done += size;
        progress(done as f64 / total);
    }
    Ok(())
}

fn files_with_extension(dir: &Path, ext: &str) -> Vec<PathBuf> {
    std::fs::read_dir(dir)
        .map(|rd| {
            rd.filter_map(Result::ok)
                .map(|e| e.path())
                .filter(|p| {
                    p.is_file() && p.extension().is_some_and(|e| e.eq_ignore_ascii_case(ext))
                })
                .collect()
        })
        .unwrap_or_default()
}

fn write_bundle(
    project: &mut Project,
    sample_rate: f64,
    manifest: &Path,
    media_dir: &Path,
    peaks_dir: &Path,
) -> Result<(), BundleError> {
    std::fs::create_dir_all(media_dir).map_err(io_err(media_dir))?;
    // Each running device's live state into its box before the graph is serialised (C++
    // `writeBundle`): every save path goes through here.
    project.snapshot_plugin_states();
    // Before any file is touched: a save that cannot hold the whole document must not start.
    if !json::fits_depth(&manifest_value(sample_rate, project.graph().to_value()), 0) {
        return Err(BundleError::TooDeep);
    }

    // THE MEDIA THE GRAPH NAMES: every clip and take box's
    // `media`, and every name the undo history can bring back. A clip deleted this session is still
    // the history's to restore, and a file swept from under it would come back as silence. Each is
    // made sure of in media/ under exactly its name: kept where it is, or copied in from the folder
    // the project lived in until now. A name with no audio anywhere is a missing file: the box keeps
    // the name for a relink.
    let source_dir = project.media_dir().map(Path::to_path_buf);
    let referenced = project.referenced_media_names();
    let mut written: Vec<String> = Vec::new();
    let mut written_peaks: Vec<String> = Vec::new();
    for name in &referenced {
        let dest = media_dir.join(name);
        let from = if dest.is_file() {
            dest.clone()
        } else {
            source_dir
                .as_ref()
                .map_or_else(|| dest.clone(), |d| d.join(name))
        };
        if keep_media(&from, &dest, peaks_dir, &mut written_peaks)? {
            written.push(name.clone());
        }
    }

    // The sweep: every *.wav nothing references any more, every *.wfc left in the media folder from
    // before sidecars moved out, and every sidecar in peaks/ nothing references.
    //
    // NOT WHEN THE PROJECT KNOWS IT IS INCOMPLETE. `written` is only a safe keep-list if everything
    // the project names was found. Sweeping against a short list turned a recoverable load into 88
    // deleted files once; the relink flow exists for exactly this state.
    // Missing means: noted missing when the project was opened, or named by a clip or take and found
    // nowhere now (C++ notes that the moment the runtime clip fails to resolve).
    let incomplete = !project.missing_media().is_empty()
        || project
            .graph_media_names()
            .iter()
            .any(|n| !written.contains(n));
    // Nor while a state kept for recovery after a crash plays media from this folder: a take
    // recorded before the crash is named by that state alone.
    // Nor when its undo history was refused: that log named media this project no longer knows of.
    let keep_all = incomplete || project.keeps_unreferenced_media();
    for f in files_with_extension(media_dir, "wav") {
        let name = f
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();
        if !keep_all && !written.contains(&name) {
            let _ = std::fs::remove_file(&f);
        }
    }
    for f in files_with_extension(media_dir, "wfc") {
        let _ = std::fs::remove_file(&f);
    }
    for f in files_with_extension(peaks_dir, "wfc") {
        let name = f
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();
        if !keep_all && !written_peaks.contains(&name) {
            let _ = std::fs::remove_file(&f);
        }
    }

    // The media index keeps what it knows about exactly the media this project still names. A view
    // property, so the save is still no edit.
    project.prune_media_index(&referenced);

    // `formatVersion` is an INTEGER beside the name, because "what can this reader cope with" is a
    // comparison. `sampleRate` is the rate this save wrote at, in the MANIFEST and not the graph:
    // writing it into a box would make a save an edit, and the next undo would take back the rate
    // instead of what the user last did. The graph is written as it is: it stores seconds, and so
    // does the file.
    let root = manifest_value(sample_rate, project.graph().to_value());
    write_text(manifest, &json::to_string(&root, json::Spacing::Pretty))?;

    // Media resolves from here on.
    project.set_media_folders(media_dir, peaks_dir);

    // FREEZES COME WITH THE PROJECT: what was cached while it had nowhere to live moves into the
    // bundle now, and freezes are written there from here on. Before the history, so a save that
    // fails later has still put the audio where the project can find it.
    let freeze_dir = super::freeze_dir_for(manifest);
    crate::freeze_files::adopt_into(project.project_id(), &freeze_dir);
    project.set_freeze_dir(Some(&freeze_dir));

    // The undo history in its OWN file beside the manifest, written AFTER it: the fingerprint it
    // carries is of the state just saved, and a history written first would name a state that
    // failed to be written. No history means no file, and a stale one goes: an empty sidecar would
    // read back as "this project has a history" and fail its fingerprint on every load.
    let history = super::history_file_for(manifest);
    let g = project.graph();
    // A log nests a level deeper than the document: one that no longer fits goes, the save stands.
    let log = (g.can_undo() || g.can_redo())
        .then(|| g.history_to_value())
        .filter(|log| json::fits_depth(log, 0));
    let Some(log) = log else {
        return match std::fs::remove_file(&history) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(io_err(&history)(e)),
            _ => Ok(()),
        };
    };
    write_text(&history, &json::to_string(&log, json::Spacing::Pretty))
}

/// `project.json`'s contents for `graph`, written at `sample_rate`.
pub(crate) fn manifest_value(sample_rate: f64, graph: zonus_box::Value) -> zonus_box::Value {
    Object::new()
        .with("format", FORMAT)
        .with("formatVersion", FORMAT_VERSION)
        .with("writtenBy", env!("CARGO_PKG_VERSION"))
        .with("sampleRate", sample_rate)
        .with("graph", graph)
        .into()
}

fn write_text(path: &Path, text: &str) -> Result<(), BundleError> {
    std::fs::write(path, text).map_err(io_err(path))
}

/// Saves a folder bundle.
pub fn save_folder(
    project: &mut Project,
    sample_rate: f64,
    folder: &Path,
) -> Result<(), BundleError> {
    std::fs::create_dir_all(folder).map_err(io_err(folder))?;
    write_bundle(
        project,
        sample_rate,
        &manifest_file_for(folder),
        &media_dir_in(folder),
        &peaks_dir_in(folder),
    )
}

/// Saves into the archive's working dir, then zips that dir into `archive`, replacing it whole.
///
/// Left out of the zip: the rendered-stretch cache (an archive is unpacked into a temp dir that is
/// deleted again, so a cache inside it survives one open and costs hundreds of megabytes in a file
/// meant to be moved and sent) and the spectral analysis files (`.wfb`, `.wfs`), for the same
/// reason. Both are regenerable. WAVs are stored, the rest deflated at level 9.
pub fn save_archive(
    project: &mut Project,
    sample_rate: f64,
    archive: &Path,
    working_dir: &Path,
) -> Result<(), BundleError> {
    save_folder(project, sample_rate, working_dir)?;

    let mut files = Vec::new();
    collect_files(working_dir, &mut files);
    files.sort();
    let renders = super::renders_dir_for(working_dir);

    let temp = archive.with_extension(format!("tmp-{}", zonus_box::Uuid::new_v4().simple()));
    let zip_err = |error: zip::result::ZipError| BundleError::Zip {
        path: archive.to_path_buf(),
        error: error.to_string(),
    };
    let result = (|| -> Result<(), BundleError> {
        let out = std::fs::File::create(&temp).map_err(io_err(&temp))?;
        let mut zip = zip::ZipWriter::new(out);
        for f in files {
            let analysis = f
                .extension()
                .is_some_and(|e| e.eq_ignore_ascii_case("wfb") || e.eq_ignore_ascii_case("wfs"));
            if f.starts_with(&renders) || analysis {
                continue;
            }
            let wav = f.extension().is_some_and(|e| e.eq_ignore_ascii_case("wav"));
            let options = if wav {
                zip::write::SimpleFileOptions::default()
                    .compression_method(zip::CompressionMethod::Stored)
            } else {
                zip::write::SimpleFileOptions::default()
                    .compression_method(zip::CompressionMethod::Deflated)
                    .compression_level(Some(9))
            };
            let rel = f.strip_prefix(working_dir).unwrap_or(&f);
            let name = rel
                .components()
                .map(|c| c.as_os_str().to_string_lossy())
                .collect::<Vec<_>>()
                .join("/");
            zip.start_file(name, options).map_err(zip_err)?;
            let bytes = std::fs::read(&f).map_err(io_err(&f))?;
            zip.write_all(&bytes).map_err(io_err(&f))?;
        }
        zip.finish().map_err(zip_err)?;
        Ok(())
    })();
    if let Err(e) = result {
        let _ = std::fs::remove_file(&temp);
        return Err(e);
    }
    std::fs::rename(&temp, archive).map_err(io_err(archive))
}

fn collect_files(dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(rd) = std::fs::read_dir(dir) else {
        return;
    };
    for e in rd.filter_map(Result::ok) {
        let p = e.path();
        if p.is_dir() {
            collect_files(&p, out);
        } else if p.is_file() {
            out.push(p);
        }
    }
}
