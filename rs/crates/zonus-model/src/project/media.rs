//! The Project Media pool and the media a project knows: the graph side of `ProjectMedia.cpp` and
//! `ProjectMediaIdentity.cpp`.
//!
//! What C++ read off the runtime clips -- a source's loaded length and channel count, whether its
//! media resolved -- the runtime reports here (`note_media_length`, `note_media_channels`,
//! `note_missing_media`). Importing a file, the library's audio, and placing reused media are the
//! runtime's (P2): a relink here is the graph half, after the runtime has imported the new file.

use std::path::Path;

use zonus_box::{Uuid, Value};

use super::Project;
use crate::media_identity::{Available, Matcher, Probe, seen_now};
use crate::media_index::{self, Entry};
use crate::schema::{key, types};

/// One row of the Project Media list: a source file the project references or registered.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct MediaPoolRow {
    /// The full path, the row's key.
    pub source_file: String,
    /// Its file name, what the list shows.
    pub name: String,
    /// From the media registry; 0 unknown.
    pub sample_rate: f64,
    /// The loaded audio's length, 0 when nothing loaded it.
    pub length_samples: i64,
    pub channels: i32,
    /// Clip and take boxes naming it.
    pub usage_count: i32,
    /// Referenced, but its audio never loaded.
    pub missing: bool,
}

/// Character by character, each upper-cased.
fn compare_ignore_case(a: &str, b: &str) -> std::cmp::Ordering {
    let up = |c: char| c.to_uppercase().next().unwrap_or(c);
    a.chars().map(up).cmp(b.chars().map(up))
}

fn file_name_of(path: &str) -> String {
    Path::new(path)
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default()
}

impl Project {
    /// Every clip box under each track, then every take under each of its comp groups: the boxes
    /// that carry a `sourceFile`, in C++'s order.
    fn media_boxes(&self) -> Vec<Uuid> {
        let mut out = Vec::new();
        for t in self.tracks() {
            out.extend(
                self.clip_ids(t)
                    .into_iter()
                    .filter(|c| self.graph.contains(*c)),
            );
            for cg in self.comp_group_ids(t) {
                out.extend(
                    self.take_ids(cg)
                        .into_iter()
                        .filter(|k| self.graph.contains(*k)),
                );
            }
        }
        out
    }

    fn source_file_of(&self, b: Uuid) -> String {
        self.graph
            .get_box(b)
            .map(|bx| bx.get(key::SOURCE_FILE).to_text())
            .unwrap_or_default()
    }

    /// The runtime reports a media's channel count, or that it has none loaded.
    pub fn note_media_channels(&mut self, media: &str, channels: Option<i32>) {
        match channels {
            Some(n) => {
                self.media_channels.insert(media.to_string(), n);
            }
            None => {
                self.media_channels.remove(media);
            }
        }
    }

    /// The Project Media list: one row per source file, from the clip and take boxes and the
    /// registry (a registered source no clip names any more is listed too), sorted by file name
    /// ignoring case. Length and channels are those of the first box's loaded media, as reported.
    pub fn media_pool(&self) -> Vec<MediaPoolRow> {
        if self.root_box().is_none() {
            return Vec::new();
        }
        let mut by_file: std::collections::BTreeMap<String, MediaPoolRow> = Default::default();
        let boxes = self.media_boxes();
        for &b in &boxes {
            let sf = self.source_file_of(b);
            if sf.is_empty() {
                continue;
            }
            let row = by_file.entry(sf.clone()).or_default();
            row.source_file = sf;
            row.usage_count += 1;
        }
        let registry = self.view_property(key::MEDIA_SOURCES);
        for v in registry.as_array().unwrap_or(&[]) {
            let sf = v.get("file").to_text();
            if !sf.is_empty() {
                let row = by_file.entry(sf.clone()).or_default();
                row.source_file = sf;
            }
        }
        for &b in &boxes {
            let media = self
                .graph
                .get_box(b)
                .map(|bx| bx.get(key::MEDIA).to_text())
                .unwrap_or_default();
            let Some(&length) = self.media_lengths.get(&media) else {
                continue;
            };
            if let Some(row) = by_file.get_mut(&self.source_file_of(b)) {
                if row.length_samples <= 0 {
                    row.length_samples = length;
                }
                // A file several boxes play keeps the width of whichever box reported one.
                if row.channels <= 0 {
                    row.channels = self.media_channels.get(&media).copied().unwrap_or(0);
                }
            }
        }
        let mut rows: Vec<MediaPoolRow> = by_file
            .into_values()
            .map(|mut row| {
                row.name = file_name_of(&row.source_file);
                row.sample_rate = self.media_source_rate(&row.source_file);
                row.missing = row.usage_count > 0 && row.length_samples == 0;
                row
            })
            .collect();
        rows.sort_by(|a, b| compare_ignore_case(&a.name, &b.name));
        rows
    }

    /// The clip and take boxes whose audio came from `source_file`.
    pub fn clips_using_source(&self, source_file: &str) -> Vec<Uuid> {
        if source_file.is_empty() {
            return Vec::new();
        }
        self.media_boxes()
            .into_iter()
            .filter(|b| self.source_file_of(*b) == source_file)
            .collect()
    }

    /// The media a clip imported from `source_file` names: what the project made of that file,
    /// and all there is of it once the original is gone (C++ `bufferForSource`, `quickReuse`).
    pub fn media_for_source(&self, source_file: &str) -> Option<String> {
        (self.clips_using_source(source_file).into_iter())
            .filter_map(|id| self.graph.get_box(id))
            .map(|b| b.get(key::MEDIA).to_text())
            .find(|n| !n.is_empty())
    }

    /// Drops a source from the registry, unless a clip still names it. View state, not undoable.
    pub fn remove_media_source(&mut self, source_file: &str) {
        if self.root_box().is_none() || source_file.is_empty() {
            return;
        }
        if !self.clips_using_source(source_file).is_empty() {
            return; // still referenced: keep the entry
        }
        let registry = self.view_property(key::MEDIA_SOURCES);
        let Some(arr) = registry.as_array() else {
            return;
        };
        let kept: Vec<Value> = arr
            .iter()
            .filter(|v| v.get("file").to_text() != source_file)
            .cloned()
            .collect();
        self.set_view_property(key::MEDIA_SOURCES, kept);
    }

    // --- media that could not be loaded --------------------------------------------------------

    /// The runtime could not resolve this media (a load, or a resolve later).
    pub fn note_missing_media(&mut self, media: &str) {
        if !media.is_empty() && !self.missing_media.iter().any(|m| m == media) {
            self.missing_media.push(media.to_string());
        }
    }

    /// How many clips and takes play media that is missing: what the report counts (C++
    /// `MissingMedia::clipCount`, summed).
    pub fn missing_media_clip_count(&self) -> usize {
        if self.missing_media.is_empty() {
            return 0;
        }
        self.graph
            .boxes_of_type(types::AUDIO_CLIP)
            .filter(|b| {
                self.missing_media
                    .iter()
                    .any(|m| names_media(b, m).is_some())
            })
            .count()
    }

    /// Whether the clip or take has audio C++ would build a runtime clip from: a media name, and
    /// not one noted missing (`resolveMedia`). What Convert to Comp takes and what makes a take row.
    pub fn plays_media(&self, clip: Uuid) -> bool {
        self.graph
            .get_box(clip)
            .is_some_and(|b| !b.get(key::MEDIA).to_text().is_empty())
            && !self.is_clip_media_missing(clip)
    }

    /// The takes of comp group `cg` that play, each with its row (its stored lane, else its place
    /// among all the takes): what C++ builds runtime clips for, so what every row-wise question
    /// (`getLane`, `laneRangeFree`, `hitTestTakeEdit`, unpacking) is asked of.
    pub fn playing_takes(&self, cg: Uuid) -> Vec<(Uuid, i32)> {
        self.take_ids(cg)
            .into_iter()
            .enumerate()
            .filter(|(_, t)| self.plays_media(*t))
            .map(|(i, t)| {
                (
                    t,
                    match self.take_lane(t) {
                        l if l >= 0 => l,
                        _ => i as i32,
                    },
                )
            })
            .collect()
    }

    /// How many take rows comp group `cg` has (C++ `CompGroup::getNumLanes`): the highest row of a
    /// take that plays, plus one. A take whose file is missing makes none.
    pub fn take_row_count(&self, cg: Uuid) -> i32 {
        (self.playing_takes(cg).into_iter())
            .map(|(_, l)| l + 1)
            .max()
            .unwrap_or(0)
    }

    /// Whether the clip or take plays media that is missing (`names_media`).
    pub fn is_clip_media_missing(&self, clip: Uuid) -> bool {
        let Some(b) = self.graph.get_box(clip) else {
            return false;
        };
        self.missing_media
            .iter()
            .any(|m| names_media(b, m).is_some())
    }

    /// The graph half of a relink, once the runtime has imported `new_name` (its file name) at
    /// `new_rate` and holds its audio under `old`: every box naming `old` -- or, from before media
    /// names, whose `sourceFile` is `old` -- now says it came from the new file, in one undoable
    /// step, and the new file's rate is registered. Returns how many boxes were relinked.
    pub fn relink_media(&mut self, old: &str, new_name: &str, new_rate: f64) -> i32 {
        if old.is_empty() || new_name.is_empty() || self.root_box().is_none() {
            return 0;
        }
        let mut relinked = 0;
        self.graph.begin_transaction();
        let ids: Vec<Uuid> = self
            .graph
            .boxes_of_type(types::AUDIO_CLIP)
            .map(|b| b.id())
            .collect();
        for id in ids {
            let Some(b) = self.graph.get_box(id) else {
                continue;
            };
            let Some(named) = names_media(b, old) else {
                continue;
            };
            if !named {
                self.graph.set(id, key::MEDIA, old);
            }
            self.graph.set(id, key::SOURCE_FILE, new_name);
            relinked += 1;
        }
        self.register_media_source(new_name, new_rate);
        self.graph.commit_transaction();
        if relinked > 0 {
            self.missing_media.retain(|m| m != old);
        }
        relinked
    }

    // --- the media index -----------------------------------------------------------------------

    /// A matcher over this project's media for one import batch. `held` names the media the
    /// runtime holds in RAM without a file yet (a glue before its first save, a session import),
    /// which can still be placed again; `probe` reads a file's rate and channels.
    pub fn media_matcher(&self, held: Vec<String>, probe: Probe) -> Matcher {
        // The import's own target: the bundle, or the scratch folder of a project never saved.
        let dir = Some(self.media_target_for_import().media);
        let index = media_index::read_index(&self.view_property(key::MEDIA_INDEX));
        let in_dir = dir.clone();
        let available: Available = Box::new(move |name: &str| {
            held.iter().any(|h| h == name)
                || in_dir.as_ref().is_some_and(|d| d.join(name).is_file())
        });
        Matcher::new(dir, index, Some(available), probe)
    }

    /// Records that `source` was read into RAM as the media `media_name` (a session import), so
    /// importing that path again reuses it. Decoded audio is not the file's bytes and its hash is
    /// unknown, so only the path matches. View state.
    pub fn record_media_seen(&mut self, media_name: &str, source: &Path, source_rate: f64) {
        if media_name.is_empty() || !source.is_file() {
            return;
        }
        let mut index = media_index::read_index(&self.view_property(key::MEDIA_INDEX));
        let e = Entry {
            name: media_name.to_string(),
            converted: true,
            source_rate,
            seen: vec![seen_now(source)],
            ..Entry::default()
        };
        media_index::merge(&mut index, &e);
        self.set_view_property(key::MEDIA_INDEX, media_index::write_index(&index));
    }

    /// Folds what an import batch learnt into the index (C++ `adoptImportedMedia`'s index half):
    /// entries without a name or without a seen path are skipped. View state, written once.
    pub fn merge_media_index(&mut self, entries: &[Entry]) {
        let mut index = media_index::read_index(&self.view_property(key::MEDIA_INDEX));
        let mut changed = false;
        for e in entries {
            if !e.name.is_empty() && !e.seen.is_empty() {
                media_index::merge(&mut index, e);
                changed = true;
            }
        }
        if changed {
            self.set_view_property(key::MEDIA_INDEX, media_index::write_index(&index));
        }
    }
}

/// Whether box `b` plays the media called `name`: `Some(true)` by the name of its media, and
/// `Some(false)` for a box without one (from before clips named their media, or an import that
/// found no file) by where its audio came from -- the whole path, or its file name after the last
/// `/` or `\` (a session written on Windows), which is how a load and an import report a file missing
/// (C++ `isClipMediaMissing` / `relinkMedia`, both fixed to the file name the same way).
fn names_media(b: &zonus_box::BoxData, name: &str) -> Option<bool> {
    if name.is_empty() {
        return None;
    }
    let media = b.get(key::MEDIA).to_text();
    if !media.is_empty() {
        return (media == name).then_some(true);
    }
    let source = b.get(key::SOURCE_FILE).to_text();
    let file = source.rsplit(['/', '\\']).next().unwrap_or_default();
    (source == name || file == name).then_some(false)
}
