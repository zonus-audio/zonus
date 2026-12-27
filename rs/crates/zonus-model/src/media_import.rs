//! One file of an import, the way the app imports it (the C++ `MediaImport`):
//! the media the project already has when the matcher finds it --
//! nothing is copied, and the file names that media -- else imported as before, copied or converted
//! into the media folder the stream target names (or held in RAM without one), with what was learnt
//! about it for the media index.
//!
//! The import's background thread calls this; it reads no project state, only the matcher, which it
//! also tells about the media it makes so a later file in the batch can match it. The batch is then
//! placed on the message thread (`Project::import_clip_batch`, `Project::merge_media_index`).

use std::path::Path;

use zonus_media::import::{StreamTarget, import_file};
use zonus_media::peaks::WaveformPeaks;
use zonus_media::source::StreamAudioSource;

use crate::media_identity::{Matcher, hash_file, seen_now};
use crate::media_index::Entry;
use crate::project::ImportedFile;

/// What one file of an import came to.
#[derive(Default)]
pub struct ImportedMedia {
    pub source_file: String,
    /// The project already has this file: the media it is, and nothing was copied.
    pub reuse_media: Option<String>,
    /// What the import learnt about the file, for the media index (nameless for audio held in RAM).
    pub identity: Entry,
    /// What the batch places: the clip's name, length, media.
    pub file: Option<ImportedFile>,
    /// The waveform built on the way, for a streamed source that cannot scan itself.
    pub peaks: Option<WaveformPeaks>,
    /// Why it failed, when there is no `file`.
    pub error: String,
}

fn stem(path: &Path) -> String {
    path.file_stem()
        .map_or_else(String::new, |s| s.to_string_lossy().into_owned())
}

/// What a batch places for `file` when the project already has it as media `name`: its length from
/// the media's header at the engine's `rate` (nothing is read), named after the file.
pub fn reused_file(
    file: &Path,
    name: &str,
    source_rate: f64,
    rate: f64,
    media_dir: Option<&Path>,
) -> ImportedFile {
    let length = media_dir
        .map(|d| d.join(name))
        .and_then(|p| StreamAudioSource::open(p, 1 << 12, rate).ok())
        .map_or(0, |s| {
            zonus_media::source::AudioSource::len(s.as_ref()) as i64
        });
    ImportedFile {
        name: stem(file),
        length,
        source_file: file.to_string_lossy().into_owned(),
        source_rate,
        media: name.to_string(),
    }
}

/// C++ `quickReuse`: every one of `files` placed from the media the project already has, by the
/// checks that read nothing -- its own media, a path imported before and unchanged since -- or, for
/// an original that is gone, the media a clip imported from that path names (placed again from
/// the Project Media list, it is all there is). None as soon as one needs reading: the import's
/// thread decides then, for all of them, so the placement keeps the files' order. Also what the
/// batch learnt, for the media index.
pub fn quick_reuse(
    project: &crate::project::Project,
    matcher: &Matcher,
    files: &[std::path::PathBuf],
    rate: f64,
) -> Option<(Vec<ImportedFile>, Vec<Entry>)> {
    if files.is_empty() {
        return None;
    }
    let media_dir = project.media_target_for_import().media;
    let (mut placed, mut learnt) = (Vec::new(), Vec::new());
    for f in files {
        let hit = matcher.quick(f);
        if hit.found() {
            learnt.push(Entry {
                name: hit.name.clone(),
                source_rate: hit.source_rate,
                seen: vec![seen_now(f)],
                ..Entry::default()
            });
            placed.push(reused_file(
                f,
                &hit.name,
                hit.source_rate,
                rate,
                Some(&media_dir),
            ));
            continue;
        }
        if f.exists() {
            return None; // needs reading
        }
        let source = f.to_string_lossy();
        let name = project.media_for_source(&source)?;
        let source_rate = project.media_source_rate(&source);
        placed.push(reused_file(f, &name, source_rate, rate, Some(&media_dir)));
    }
    Some((placed, learnt))
}

/// C++ `importOrReuse`. `rate` is the engine's; `media_dir` is where a reused name lives, to
/// measure it.
pub fn import_or_reuse(
    matcher: &mut Matcher,
    file: &Path,
    rate: f64,
    media_dir: Option<&Path>,
    stream: Option<&StreamTarget<'_>>,
    on_progress: &mut dyn FnMut(f64),
) -> ImportedMedia {
    let mut out = ImportedMedia {
        source_file: file.to_string_lossy().into_owned(),
        ..ImportedMedia::default()
    };
    let hit = matcher.find(file);
    if hit.found() {
        out.identity = Entry {
            name: hit.name.clone(),
            source_rate: hit.source_rate,
            seen: vec![seen_now(file)],
            ..Entry::default()
        };
        out.file = Some(reused_file(
            file,
            &hit.name,
            hit.source_rate,
            rate,
            media_dir,
        ));
        out.reuse_media = Some(hit.name);
        on_progress(1.0);
        return out;
    }
    let imported = match import_file(file, rate, stream, on_progress) {
        Ok(i) => i,
        Err(e) => {
            out.error = e.to_string();
            return out;
        }
    };
    // In the media folder by its name; held in RAM (a file that could not be streamed) it is the
    // original, by its path.
    let media = imported.file.media.as_deref().map(|m| {
        m.file_name()
            .map_or_else(String::new, |n| n.to_string_lossy().into_owned())
    });
    out.file = Some(ImportedFile {
        name: imported.name.clone(),
        length: zonus_media::source::AudioSource::len(imported.source.as_ref()) as i64,
        source_file: out.source_file.clone(),
        source_rate: imported.source_rate,
        media: media.clone().unwrap_or_else(|| out.source_file.clone()),
    });
    out.peaks = imported.peaks;
    let Some(name) = media else {
        return out; // held in RAM: no file the index could describe
    };
    let mut e = Entry {
        name,
        converted: imported.file.converted,
        source_rate: imported.source_rate,
        seen: vec![seen_now(file)],
        ..Entry::default()
    };
    if imported.file.converted {
        // The source is not in the project, so what it was has to be kept now to know it again.
        e.source_size = std::fs::metadata(file).map_or(0, |m| m.len() as i64);
        e.source_hash = hash_file(file);
        e.source_channels = imported.file.source_channels as i32;
    }
    matcher.add(&e);
    out.identity = e;
    out
}
