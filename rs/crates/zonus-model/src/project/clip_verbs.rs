//! The clip verbs that rest on a clip's audio (C++ `normalizeClip`, `canExplodeClip`,
//! `explodeClipsToTracks`, `glueClips`): the runtime answers what the audio says -- a peak, a
//! channel count, a render written as media (`zonus-engine`'s `clip_audio`) -- and these make the
//! edit from it, each one undo step.

use zonus_box::{Uuid, Value, uuid_to_string};

use super::{ImportedFile, Project};
use crate::boxtime;
use crate::clip_channel_modes;
use crate::schema::{self, key, types};

impl Project {
    /// Normalise to 0 dBFS: the gain becomes the inverse of `peak`, the window's peak on the
    /// channels the clip plays. One undo step; a silent clip is left alone.
    pub fn normalize_clip(&mut self, clip: Uuid, peak: f32) {
        if self.is_clip_edit_locked(clip) || peak <= 0.0 {
            return;
        }
        self.set_clip_gain(clip, 1.0 / peak);
    }

    /// Whether Explode to Tracks applies: an unlocked TRACK clip (a take has no track of its own)
    /// whose original source has `channels` channels, at least two.
    pub fn can_explode_clip(&self, clip: Uuid, channels: usize) -> bool {
        !self.is_clip_edit_locked(clip)
            && self.graph.contains(clip)
            && self.track_of_clip(clip).is_some()
            && channels >= 2
    }

    /// Each clip (with its source's channel count) onto a new track per channel, as one undo step:
    /// the new clips, in order. See [`Self::explode_clip_in_transaction`].
    pub fn explode_clips_to_tracks(&mut self, clips: &[(Uuid, usize)]) -> Vec<Uuid> {
        let todo: Vec<(Uuid, usize)> = clips
            .iter()
            .copied()
            .filter(|(c, n)| self.can_explode_clip(*c, *n))
            .collect();
        let mut created = Vec::new();
        if todo.is_empty() {
            return created;
        }
        self.graph.begin_transaction();
        for (clip, channels) in todo {
            self.explode_clip_in_transaction(clip, channels, &mut created);
        }
        self.graph.commit_transaction();
        created
    }

    /// One track per channel, named "<clip> ch N", right after the source track in channel order
    /// and in its folder, each holding a copy of the clip -- every property, `media` with them, so
    /// the copy plays the source the original plays -- set to that one channel. The original stays,
    /// muted: the new tracks play what it played, and a muted original is a way back that needs no
    /// undo. The copies keep the original's own mute.
    fn explode_clip_in_transaction(
        &mut self,
        clip: Uuid,
        channels: usize,
        created: &mut Vec<Uuid>,
    ) {
        let (Some(src_track), Some(b)) = (self.track_of_clip(clip), self.graph.get_box(clip))
        else {
            return;
        };
        let props: Vec<(String, Value)> = b
            .properties()
            .map(|(k, v)| (k.to_string(), v.clone()))
            .collect();
        let clip_name = b.get(key::NAME).to_text();
        let parent = self.parent_of(src_track);
        let root = self.root;
        // Read from the root NOW, so a second clip in the same selection lands after the tracks the
        // first one added.
        let mut order = self
            .graph
            .get_box(root)
            .map(|r| schema::child_ids(r, key::TRACKS))
            .unwrap_or_default();
        let mut at = order
            .iter()
            .position(|t| *t == src_track)
            .map_or(order.len(), |i| i + 1);
        for ch in 0..channels {
            let name = self.unique_track_name(&format!("{clip_name} ch {}", ch + 1));
            let tb = self.graph.create_box(types::TRACK);
            schema::init_track_box(&mut self.graph, tb, &name, parent);
            schema::append_child(&mut self.graph, root, key::TRACKS, tb);
            let nc = self.graph.create_box(types::AUDIO_CLIP);
            for (k, v) in &props {
                self.graph.set(nc, k, v.clone());
            }
            self.graph
                .set(nc, key::CHANNEL_MODE, clip_channel_modes::SINGLE);
            self.graph.set(nc, key::CHANNEL_INDEX, ch as i32);
            schema::append_child(&mut self.graph, tb, key::CLIPS, nc);
            created.push(nc);
            order.insert(at, tb); // appended above; the order is rewritten below
            at += 1;
        }
        let ordered: Vec<Value> = order.iter().map(|u| uuid_to_string(*u).into()).collect();
        self.graph.set(root, key::TRACKS, ordered);
        self.graph.set(clip, key::MUTED, true);
    }

    /// The clips among `clips` on `track` consolidated into one (C++ `glueClips`), as one undo
    /// step: `file` is their render (`clip_audio::render_clips`, written as media), starting at
    /// `start`. The new clip takes the leftmost clip's name and colour, at unity gain with no
    /// fades; every listed clip on the track is deleted and the crossfades redone. Nil for fewer
    /// than two of them on the track.
    pub fn glue_clips(
        &mut self,
        track: Uuid,
        clips: &[Uuid],
        file: &ImportedFile,
        start: i64,
    ) -> Uuid {
        let on_track: Vec<Uuid> = self
            .clip_ids(track)
            .into_iter()
            .filter(|c| clips.contains(c))
            .collect();
        if on_track.len() < 2 || file.length <= 0 {
            return Uuid::nil();
        }
        let tc = self.time_conv();
        let Some(leftmost) = on_track
            .iter()
            .filter_map(|c| self.graph.get_box(*c))
            .min_by_key(|b| boxtime::start(b, &tc))
        else {
            return Uuid::nil();
        };
        let named = ImportedFile {
            name: leftmost.get(key::NAME).to_text(),
            ..file.clone()
        };
        let colour = leftmost.get(key::COLOUR).to_int();
        self.register_media_source(&file.source_file, file.source_rate);
        self.graph.begin_transaction();
        let id = self.materialize_clip(track, &named, start);
        self.graph.set(id, key::COLOUR, colour);
        for c in &on_track {
            schema::remove_child(&mut self.graph, track, key::CLIPS, *c);
            self.graph.delete_box(*c);
        }
        self.crossfade_overlaps(track);
        self.graph.commit_transaction();
        id
    }

    /// Every comp group of `track` replaced by its render (C++ `flattenCompGroups`), ONE undo
    /// step: the comps and their takes removed, then a clip named "Comp" per render -- `baked`, the
    /// written media of `render_comp_groups` and the start of each -- at its start, offset 0, its
    /// whole length. The clips it made; none when the track is locked or has no comps.
    pub fn flatten_comp_groups(&mut self, track: Uuid, baked: &[(ImportedFile, i64)]) -> Vec<Uuid> {
        let comps = self.comp_group_ids(track);
        if comps.is_empty() || self.is_track_edit_locked(track) || self.track_box(track).is_none() {
            return Vec::new();
        }
        for (file, _) in baked {
            self.register_media_source(&file.source_file, file.source_rate);
        }
        self.graph.begin_transaction();
        self.remove_comp_groups_in_transaction(&comps);
        let made = baked
            .iter()
            .filter(|(file, _)| file.length > 0)
            .map(|(file, start)| {
                let named = ImportedFile {
                    name: "Comp".into(),
                    ..file.clone()
                };
                self.materialize_clip(track, &named, *start)
            })
            .collect();
        self.graph.commit_transaction();
        made
    }
}
