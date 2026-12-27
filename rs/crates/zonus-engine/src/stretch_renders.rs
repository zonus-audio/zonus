//! The stretch-render cache in the bundle (the C++ `ProjectBundleRenders`): `renders/<clip box
//! id>.wav` with its `.wfc` peaks beside it, and `renders/index.json` naming each file's key.
//!
//! Derived data, and treated as such: a failure here never fails a save or a load, because
//! everything in it can be made again from the media and the boxes. What it buys is not having to
//! -- opening a project would otherwise render every stretched clip again.
//!
//! Written as 32-bit FLOAT: this cache is what is played AND exported, so quantising it would make
//! a bounce from the cache differ from one after a fresh render. The index carries the render KEY: a
//! file whose key disagrees is the answer to a different question and is simply never matched.
//!
//! The model saves the document (`zonus_model::bundle`); whoever saves calls [`write`] beside it
//! and [`read`] on open, before the first build, so the cache is in place before anything renders.
//!
//! **Nothing here is read into memory.** A render kept in the bundle is played from its file: a
//! build opens it through its `MediaCache` like a clip's media -- streamed when the build streams,
//! kept across rebuilds -- where reading them all cost their whole size in RAM on open (a
//! five-minute stereo clip is about 115 MB of float). One at another rate than the engine's is the
//! answer to a question no build is asking (the key holds the rate): it waits as a
//! `StretchOnDisk` until a build asks for exactly its key, and a save keeps it either way.

use std::collections::HashMap;
use std::path::Path;

use zonus_box::json::{self, Spacing};
use zonus_box::{Object, Uuid, Value, uuid_from_str};
use zonus_media::peaks::WaveformPeaks;
use zonus_model::bundle::renders_dir_for;
use zonus_wav::{SampleFormat, WavSpec};

use crate::stretch_cache::{StretchCache, StretchEntry, StretchKey, StretchOnDisk};

const INDEX: &str = "index.json";

fn key_of(e: &Value) -> StretchKey {
    StretchKey {
        ratio: e.get("ratio").to_double(),
        semitones: e.get("semitones").to_double(),
        formants: e.get("formants").to_bool(),
        draft: e.get("draft").to_bool(),
        warp_key: e.get("warpKey").to_int64(),
        rate: e.get("rate").to_double(),
    }
}

/// The clip's id as 32 lower-case hex digits.
fn file_name(clip: Uuid) -> String {
    format!("{}.wav", clip.simple())
}

/// Writes every kept render into `bundle_folder`'s `renders/`. An unchanged file (same name, same
/// key) keeps its bytes: a render is a hundred megabytes and a project is saved constantly. Files
/// nothing references any more go. With caching declined, the folder goes: saying no to the cache
/// asks for the disk back.
pub fn write(bundle_folder: &Path, cache: &StretchCache, caching_enabled: bool) {
    let dir = renders_dir_for(bundle_folder);
    if !caching_enabled {
        let _ = std::fs::remove_dir_all(&dir);
        return;
    }
    let renders: Vec<(Uuid, &StretchEntry)> = cache.renders().collect();
    if !renders.is_empty() && std::fs::create_dir_all(&dir).is_err() {
        return; // best-effort: no cache this time, the next open renders again
    }
    let on_disk: HashMap<String, StretchKey> = std::fs::read_to_string(dir.join(INDEX))
        .ok()
        .map(|t| json::parse_or_void(&t))
        .and_then(|v| {
            v.as_array().map(|a| {
                a.iter()
                    .map(|e| (e.get("file").to_text(), key_of(e)))
                    .collect()
            })
        })
        .unwrap_or_default();

    let mut index = Vec::new();
    let mut written = Vec::new();
    for (clip, entry) in renders {
        let Some(buffer) = &entry.buffer else {
            // Played from its file: kept where it is, or copied into a bundle saved elsewhere.
            if let Some(file) = &entry.file {
                let name = file_name(clip);
                if keep_file(file, &dir.join(&name)) {
                    index.push(index_entry(clip, &name, &entry.key));
                    written.push(name);
                }
            }
            continue;
        };
        let name = file_name(clip);
        let path = dir.join(&name);
        let unchanged = path.is_file() && on_disk.get(&name).is_some_and(|k| k.matches(&entry.key));
        if !unchanged {
            let mut channels = vec![vec![0.0f32; buffer.len()]; buffer.channels()];
            {
                let mut views: Vec<&mut [f32]> =
                    channels.iter_mut().map(Vec::as_mut_slice).collect();
                buffer.read(0, &mut views);
            }
            let spec = WavSpec {
                channels: channels.len().max(1) as u16,
                sample_rate: entry.key.rate as u32,
                format: SampleFormat::Float32,
            };
            let views: Vec<&[f32]> = channels.iter().map(Vec::as_slice).collect();
            let written_whole = replace_file(&path, |tmp| {
                zonus_wav::write_file(tmp, spec, None, &views).is_ok()
            });
            if !written_whole {
                continue;
            }
            // Its own peaks beside it: a stretched clip draws from its render.
            let mut peaks = WaveformPeaks::default();
            peaks.build(&channels);
            let _ = std::fs::write(path.with_extension("wfc"), peaks.to_bytes());
        }
        index.push(index_entry(clip, &name, &entry.key));
        written.push(name);
    }
    // Left on disk at another rate: kept where it is, or copied into a bundle saved elsewhere.
    for (clip, render) in cache.on_disk() {
        let name = file_name(clip);
        if keep_file(&render.path, &dir.join(&name)) {
            index.push(index_entry(clip, &name, &render.key));
            written.push(name);
        }
    }
    if !dir.is_dir() {
        return;
    }
    // Orphans: a clip deleted, or rendered again under a new key, leaves a file nothing names.
    if let Ok(rd) = std::fs::read_dir(&dir) {
        for f in rd.filter_map(Result::ok).map(|e| e.path()) {
            let ext = f.extension().and_then(|e| e.to_str()).unwrap_or("");
            let wav = f.with_extension("wav");
            let named = wav
                .file_name()
                .is_some_and(|n| written.iter().any(|w| n == w.as_str()));
            if (ext.eq_ignore_ascii_case("wav") || ext.eq_ignore_ascii_case("wfc")) && !named {
                let _ = std::fs::remove_file(&f);
            }
        }
    }
    if index.is_empty() {
        let _ = std::fs::remove_dir_all(&dir); // nothing cached: no empty folder left behind
        return;
    }
    let _ = std::fs::write(
        dir.join(INDEX),
        json::to_string(&Value::from(index), Spacing::Pretty),
    );
}

/// One render's line in the index.
fn index_entry(clip: Uuid, name: &str, k: &StretchKey) -> Value {
    Value::from(
        Object::new()
            .with("clip", clip.simple().to_string().as_str())
            .with("file", name)
            .with("ratio", k.ratio)
            .with("semitones", k.semitones)
            .with("formants", k.formants)
            .with("draft", k.draft)
            .with("warpKey", k.warp_key)
            .with("rate", k.rate),
    )
}

/// `path` replaced by what `make` writes into a file beside it, renamed over it once whole -- never
/// truncated in place. A render is played from its file through a memory map, and a mapped file
/// cut short is a bus error on the next page read (`zonus_wav::MappedWav`); renamed over, the old
/// file lives on for whoever still maps it. False, and nothing replaced, when `make` fails.
fn replace_file(path: &Path, make: impl FnOnce(&Path) -> bool) -> bool {
    let tmp = path.with_extension("wav.part");
    let _ = std::fs::remove_file(&tmp);
    if make(&tmp) && std::fs::rename(&tmp, path).is_ok() {
        return true;
    }
    let _ = std::fs::remove_file(&tmp);
    false
}

/// A render file `from` kept as `to`: left alone when it already is, else copied with its `.wfc`.
/// False when there is nothing there or the copy failed: the save then drops it, best-effort.
fn keep_file(from: &Path, to: &Path) -> bool {
    if from == to {
        return to.is_file();
    }
    let ok = to
        .parent()
        .is_some_and(|d| std::fs::create_dir_all(d).is_ok())
        && replace_file(to, |tmp| std::fs::copy(from, tmp).is_ok());
    if ok {
        let _ = std::fs::copy(from.with_extension("wfc"), to.with_extension("wfc"));
    }
    ok
}

/// The renders `bundle_folder` keeps, into `cache` (an entry already there wins), nothing read but
/// the index and the headers: those at `rate` (the engine's; 0 takes them all) as entries played
/// from their files, the others left waiting on disk (`StretchOnDisk`). Returns how many entries
/// it made.
pub fn read(bundle_folder: &Path, cache: &mut StretchCache, rate: f64) -> usize {
    let dir = renders_dir_for(bundle_folder);
    let Some(entries) = std::fs::read_to_string(dir.join(INDEX))
        .ok()
        .map(|t| json::parse_or_void(&t))
        .filter(Value::is_array)
    else {
        return 0;
    };
    let mut restored = 0;
    for e in entries.as_array().unwrap_or_default() {
        let path = dir.join(e.get("file").to_text());
        let (clip, key) = (uuid_from_str(&e.get("clip").to_text()), key_of(e));
        if rate > 0.0 && key.rate > 0.0 && (key.rate - rate).abs() > 1.0e-6 {
            if path.is_file() {
                cache.restore_on_disk(clip, StretchOnDisk { key, path });
            }
            continue;
        }
        if !zonus_wav::read_info(&path).is_ok_and(|i| i.frames > 0) {
            continue;
        }
        cache.restore(clip, StretchEntry::on_file(key, path));
        restored += 1;
    }
    restored
}
