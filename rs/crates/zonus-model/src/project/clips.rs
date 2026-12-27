//! Audio clips on tracks: the graph side of `ProjectClips.cpp`, and `crossfadeOverlaps`.
//!
//! A clip is its box: where it sits, the window into its media, how it fades and plays. C++ built a
//! runtime clip from each box; that is the engine's (P2). Two things here need the runtime and wait
//! for it: clamping a window when looping is switched off (the source length), and normalising (the
//! audio's peak).

use std::collections::BTreeMap;

use zonus_box::{Object, Uuid, Value};

use super::Project;
use super::clip_internal::{apply_stretch_ratio_to_box, read_media_rate};
use super::track_props::accepted_name;
use crate::boxtime;
use crate::schema::{self, ClipSpec, key, types};
use crate::tempo_map::{beats_to_ticks, ticks_to_beats};

/// A new clip: its window in samples at the engine's rate, its gain, the rate its source was
/// recorded at (for the media registry), and the media it plays.
#[derive(Clone, Debug, PartialEq)]
pub struct ClipInput {
    pub name: String,
    pub start: i64,
    pub offset: i64,
    pub length: i64,
    /// Float, as the C++ runtime clip holds it.
    pub gain: f32,
    pub source_rate: f64,
    pub media: String,
}

impl Default for ClipInput {
    fn default() -> Self {
        Self {
            name: String::new(),
            start: 0,
            offset: 0,
            length: 0,
            gain: 1.0,
            source_rate: 0.0,
            media: String::new(),
        }
    }
}

type Interval = (i64, i64); // [start, end)

impl Project {
    // --- the media registry (root view state) --------------------------------------------------

    /// Records a source file's rate on the root's `mediaSources`, one entry per file, as view state.
    /// An upsert, every entry rebuilt fresh: refreshing one in place changed what the box held behind
    /// the graph's back, and the write-back then compared the array with itself.
    pub fn register_media_source(&mut self, source_file: &str, rate: f64) {
        if self.root_box().is_none() || source_file.is_empty() || rate <= 0.0 {
            return;
        }
        let entry = |file: &str, r: f64| -> Value {
            Object::new()
                .with("file", file)
                .with("sampleRate", r)
                .into()
        };
        let existing = self.view_property(key::MEDIA_SOURCES);
        let mut arr: Vec<Value> = Vec::new();
        let mut found = false;
        for v in existing.as_array().unwrap_or(&[]) {
            let o = v.as_object();
            let file = o
                .and_then(|o| o.get("file"))
                .map(Value::to_text)
                .unwrap_or_default();
            let r = o
                .and_then(|o| o.get("sampleRate"))
                .map_or(0.0, Value::to_double);
            if file == source_file {
                if (r - rate).abs() < 1.0e-9 {
                    return; // known, and at this rate: nothing to write
                }
                found = true;
            }
            arr.push(entry(&file, if file == source_file { rate } else { r }));
        }
        if !found {
            arr.push(entry(source_file, rate));
        }
        self.set_view_property(key::MEDIA_SOURCES, arr);
    }

    pub fn media_source_rate(&self, source_file: &str) -> f64 {
        self.root_box()
            .map_or(0.0, |r| read_media_rate(r, source_file))
    }

    /// The registry's rate for the clip's source, else the legacy per-clip key; 0 is unknown.
    pub fn resolve_clip_source_rate(&self, clip: Uuid) -> f64 {
        let Some(b) = self.graph.get_box(clip) else {
            return 0.0;
        };
        let r = self.media_source_rate(&b.get(key::SOURCE_FILE).to_text());
        if r > 0.0 {
            r
        } else {
            b.get(key::SOURCE_SAMPLE_RATE).to_double()
        }
    }

    pub fn clip_source_file(&self, clip: Uuid) -> String {
        self.graph
            .get_box(clip)
            .map(|b| b.get(key::SOURCE_FILE).to_text())
            .unwrap_or_default()
    }

    // --- which track holds which clip --------------------------------------------------------

    pub fn clip_ids(&self, track: Uuid) -> Vec<Uuid> {
        self.track_box(track)
            .map(|b| schema::child_ids(b, key::CLIPS))
            .unwrap_or_default()
    }

    /// The index in `tracks()` of the track holding the clip; a take has none.
    pub fn track_index_of_clip(&self, clip: Uuid) -> Option<usize> {
        self.tracks()
            .iter()
            .position(|t| self.clip_ids(*t).contains(&clip))
    }

    pub fn track_of_clip(&self, clip: Uuid) -> Option<Uuid> {
        self.track_index_of_clip(clip).map(|i| self.tracks()[i])
    }

    pub fn is_clip_edit_locked(&self, clip: Uuid) -> bool {
        self.track_of_clip(clip)
            .is_some_and(|t| self.is_track_edit_locked(t))
    }

    pub(crate) fn unlocked_clips(&self, clips: &[Uuid]) -> Vec<Uuid> {
        clips
            .iter()
            .copied()
            .filter(|c| !self.is_clip_edit_locked(*c))
            .collect()
    }

    pub(super) fn track_takes_clips(&self, index: Option<usize>) -> bool {
        index
            .and_then(|i| self.tracks().get(i).copied())
            .is_some_and(|t| self.caps(t).is_some_and(|c| c.allows_clips()))
    }

    pub(super) fn track_at_row(&self, order: &[usize], row: i64) -> Option<usize> {
        if order.is_empty() {
            let last = (self.num_tracks() as i64 - 1).max(0);
            return Some(row.clamp(0, last) as usize);
        }
        order
            .get(row.clamp(0, order.len() as i64 - 1) as usize)
            .copied()
    }

    /// The track a paste or an import lands on (`clipTargetIndex`): `track` when it takes clips,
    /// else the top one in the view's `order` that does, else the first in the project's.
    pub fn clip_target_index(&self, track: Option<Uuid>, order: &[usize]) -> Option<usize> {
        let ids = self.tracks();
        let takes = |i: usize| {
            ids.get(i)
                .and_then(|t| self.caps(*t))
                .is_some_and(|c| c.allows_clips())
        };
        if let Some(i) = track.and_then(|t| ids.iter().position(|x| *x == t))
            && takes(i)
        {
            return Some(i);
        }
        order
            .iter()
            .copied()
            .find(|&i| takes(i))
            .or_else(|| (0..ids.len()).find(|&i| takes(i)))
    }

    /// Where an item on track `index` lands when a move shifts it `delta` ROWS of the view's
    /// `order` (track indices top to bottom; empty means the project's own order). Rows, not
    /// indices, because rows are what the eye counts. A track with no row keeps its items (nobody
    /// can see where they would go), and so does one whose target refuses clips.
    pub fn lane_target(&self, order: &[usize], index: usize, delta: i64) -> usize {
        if delta == 0 || index >= self.num_tracks() {
            return index;
        }
        let row = if order.is_empty() {
            index as i64
        } else {
            match order.iter().position(|i| *i == index) {
                Some(r) => r as i64,
                None => return index,
            }
        };
        let target = self.track_at_row(order, row + delta);
        if self.track_takes_clips(target) {
            target.unwrap_or(index)
        } else {
            index
        }
    }

    // --- adding, moving, trimming --------------------------------------------------------------

    /// Adds a clip to a track, as one undo step, and records its source rate in the registry. The
    /// master plays no clips and a VCA has no signal path for one: nil for either.
    pub fn add_clip(&mut self, track: Uuid, input: &ClipInput, source_file: &str) -> Uuid {
        if !self.caps(track).is_some_and(|c| c.allows_clips()) {
            return Uuid::nil();
        }
        self.register_media_source(source_file, input.source_rate);
        let spec = ClipSpec {
            name: input.name.clone(),
            start: input.start,
            offset: input.offset,
            length: input.length,
            gain: f64::from(input.gain),
            source_file: source_file.into(),
            media: input.media.clone(),
        };
        let tc = self.time_conv();
        schema::add_clip(&mut self.graph, track, &tc, &spec)
    }

    /// Moves a clip (never before zero). A follow-tempo clip lands on a different part of the curve,
    /// so the move and the re-stretch it implies are one undo step.
    pub fn move_clip(&mut self, clip: Uuid, new_start: i64) {
        if self.is_clip_edit_locked(clip) {
            return;
        }
        let Some(b) = self.graph.get_box(clip) else {
            return;
        };
        let tc = self.time_conv();
        if !b.get(key::FOLLOW_TEMPO).to_bool() {
            boxtime::set_start(&mut self.graph, clip, new_start.max(0), &tc);
            return;
        }
        let map = self.tempo_map();
        self.graph.begin_transaction();
        boxtime::set_start(&mut self.graph, clip, new_start.max(0), &tc);
        let wanted = self
            .graph
            .get_box(clip)
            .map_or(0.0, |b| self.follow_tempo_ratio_for(b, &map));
        if wanted > 0.0 {
            apply_stretch_ratio_to_box(&mut self.graph, clip, &tc, wanted);
        }
        self.graph.commit_transaction();
    }

    /// Moves a selection by `delta` samples and `lane_delta` rows of `order`, re-parenting where the
    /// lane changes, then re-crossfades every track it touched. No transaction of its own. Audio
    /// clips only: a MIDI clip in the same selection moves as a placement elsewhere.
    pub fn move_clips_in_transaction(
        &mut self,
        selection: &[Uuid],
        delta: i64,
        lane_delta: i64,
        order: &[usize],
    ) {
        let tc = self.time_conv();
        let mut affected: Vec<Uuid> = Vec::new();
        for id in self.unlocked_clips(selection) {
            if self
                .graph
                .get_box(id)
                .is_none_or(|b| b.box_type() != types::AUDIO_CLIP)
            {
                continue;
            }
            if let Some(cur) = self.track_index_of_clip(id) {
                let tracks = self.tracks();
                push_unique(&mut affected, tracks[cur]);
                let target = self.lane_target(order, cur, lane_delta);
                if target != cur {
                    schema::remove_child(&mut self.graph, tracks[cur], key::CLIPS, id);
                    schema::append_child(&mut self.graph, tracks[target], key::CLIPS, id);
                    push_unique(&mut affected, tracks[target]);
                }
            }
            let cur = self.graph.get_box(id).map_or(0, |b| boxtime::start(b, &tc));
            boxtime::set_start(&mut self.graph, id, (cur + delta).max(0), &tc);
        }
        for t in affected {
            self.crossfade_overlaps(t);
        }
    }

    /// The same, as one undo step.
    pub fn move_clips(&mut self, selection: &[Uuid], delta: i64, lane_delta: i64, order: &[usize]) {
        let clips = self.unlocked_clips(selection);
        if (delta == 0 && lane_delta == 0) || clips.is_empty() {
            return;
        }
        self.graph.begin_transaction();
        self.move_clips_in_transaction(&clips, delta, lane_delta, order);
        self.graph.commit_transaction();
    }

    /// Sets the whole window, as one undo step. A following clip has just changed how much grid it
    /// covers, so that is re-measured too.
    pub fn trim_clip(&mut self, clip: Uuid, new_start: i64, new_offset: i64, new_length: i64) {
        if self.is_clip_edit_locked(clip) || !self.graph.contains(clip) {
            return;
        }
        let tc = self.time_conv();
        // A looped clip's front trimmed: its head stays inside the part its loop repeats.
        let new_offset = self.loop_wrapped_offset(clip, new_offset);
        self.graph.begin_transaction();
        boxtime::set_start(&mut self.graph, clip, new_start, &tc);
        boxtime::set_offset(&mut self.graph, clip, new_offset, &tc);
        boxtime::set_length(&mut self.graph, clip, new_length, &tc);
        self.remeasure_follow_beats(clip);
        if let Some(t) = self.track_of_clip(clip) {
            self.crossfade_overlaps(t);
        }
        self.graph.commit_transaction();
    }

    /// Moves the edit point between two clips, keeping the audio where it is: the right clip's
    /// window follows its new start. The boundary must stay strictly inside the pair.
    pub fn roll_clip_boundary(&mut self, left: Uuid, right: Uuid, boundary: i64) {
        if self.is_clip_edit_locked(left) {
            return;
        }
        let tc = self.time_conv();
        let (Some(lb), Some(rb)) = (self.graph.get_box(left), self.graph.get_box(right)) else {
            return;
        };
        let l_start = boxtime::start(lb, &tc);
        let (r_start, r_off) = (boxtime::start(rb, &tc), boxtime::offset(rb, &tc));
        let r_end = r_start + boxtime::length(rb, &tc);
        if boundary <= l_start || boundary >= r_end {
            return;
        }
        self.graph.begin_transaction();
        boxtime::set_length(&mut self.graph, left, boundary - l_start, &tc);
        boxtime::set_start(&mut self.graph, right, boundary, &tc);
        let r_off = self.loop_wrapped_offset(right, r_off + (boundary - r_start));
        boxtime::set_offset(&mut self.graph, right, r_off, &tc);
        boxtime::set_length(&mut self.graph, right, r_end - boundary, &tc);
        if let Some(t) = self.track_of_clip(left) {
            self.crossfade_overlaps(t);
        }
        self.graph.commit_transaction();
    }

    // --- properties ----------------------------------------------------------------------------

    fn set_on_clip(&mut self, clip: Uuid, key: &str, value: impl Into<Value>) {
        if !self.is_clip_edit_locked(clip) && self.graph.contains(clip) {
            self.graph.set(clip, key, value);
        }
    }

    pub fn set_clip_gain(&mut self, clip: Uuid, gain: f32) {
        self.set_on_clip(clip, key::GAIN, f64::from(gain));
    }

    pub fn set_clip_name(&mut self, clip: Uuid, name: &str) {
        if let Some(n) = accepted_name(name) {
            self.set_on_clip(clip, key::NAME, n);
        }
    }

    pub fn set_clip_reversed(&mut self, clip: Uuid, reversed: bool) {
        self.set_on_clip(clip, key::REVERSED, reversed);
    }

    pub fn set_clip_phase_invert(&mut self, clip: Uuid, invert: bool) {
        self.set_on_clip(clip, key::PHASE_INVERT, invert);
    }

    /// The mode (0 normal, 1 downmix, 2 single, 3 pair) and its first channel are one choice.
    pub fn set_clip_channel_mode(&mut self, clip: Uuid, mode: i32, first_channel: i32) {
        if self.is_clip_edit_locked(clip) || !self.graph.contains(clip) {
            return;
        }
        self.graph.transaction(|g| {
            g.set(clip, key::CHANNEL_MODE, mode);
            g.set(clip, key::CHANNEL_INDEX, first_channel.max(0));
        });
    }

    pub fn set_clip_muted(&mut self, clip: Uuid, muted: bool) {
        self.set_on_clip(clip, key::MUTED, muted);
    }

    /// 0 (alpha 0) means inherit the track's colour.
    pub fn set_clip_colour(&mut self, clip: Uuid, argb: u32) {
        self.set_on_clip(clip, key::COLOUR, argb as i32);
    }

    /// A take-folder star: 0 or 1.
    pub fn set_clip_rating(&mut self, clip: Uuid, rating: i32) {
        self.set_on_clip(clip, key::RATING, rating.clamp(0, 1));
    }

    pub fn clip_rating(&self, clip: Uuid) -> i32 {
        self.graph
            .get_box(clip)
            .map_or(0, |b| b.get(key::RATING).to_int())
    }

    fn set_fade(&mut self, clip: Uuid, len: i64, curve: i32, fade_in: bool) {
        if self.is_clip_edit_locked(clip) || !self.graph.contains(clip) {
            return;
        }
        let tc = self.time_conv();
        let (curve_key, xfade_key) = if fade_in {
            (key::FADE_IN_CURVE, key::FADE_IN_XFADE)
        } else {
            (key::FADE_OUT_CURVE, key::FADE_OUT_XFADE)
        };
        self.graph.begin_transaction();
        if fade_in {
            boxtime::set_fade_in(&mut self.graph, clip, len.max(0), &tc);
        } else {
            boxtime::set_fade_out(&mut self.graph, clip, len.max(0), &tc);
        }
        self.graph.set(clip, curve_key, curve);
        self.graph.set(clip, xfade_key, false); // a hand-set fade is manual, not an auto-crossfade
        self.graph.commit_transaction();
    }

    pub fn set_clip_fade_in(&mut self, clip: Uuid, len: i64, curve: i32) {
        self.set_fade(clip, len, curve, true);
    }

    pub fn set_clip_fade_out(&mut self, clip: Uuid, len: i64, curve: i32) {
        self.set_fade(clip, len, curve, false);
    }

    /// Both edges at once, on a clip or a comp-group box (they share the fade keys).
    pub fn remove_fades(&mut self, b: Uuid) {
        if self.is_clip_edit_locked(b) || !self.graph.contains(b) {
            return;
        }
        let tc = self.time_conv();
        self.graph.begin_transaction();
        boxtime::set_fade_in(&mut self.graph, b, 0, &tc);
        boxtime::set_fade_out(&mut self.graph, b, 0, &tc);
        self.graph.commit_transaction();
    }

    // --- split and remove ----------------------------------------------------------------------

    /// Cuts a clip in two at a timeline sample strictly inside it, as one undo step, and returns the
    /// right half. The left keeps its fade-in (clamped) and loses its fade-out; the right starts
    /// with no fade at the cut and keeps the fade-out; both play as the original did, stretch and
    /// all, each re-measuring the grid it covers.
    pub fn split_clip(&mut self, clip: Uuid, at: i64) -> Uuid {
        if self.is_clip_edit_locked(clip) {
            return Uuid::nil();
        }
        let (Some(b), Some(track)) = (self.graph.get_box(clip), self.track_of_clip(clip)) else {
            return Uuid::nil();
        };
        let tc = self.time_conv();
        let (start, offset, length) = (
            boxtime::start(b, &tc),
            boxtime::offset(b, &tc),
            boxtime::length(b, &tc),
        );
        let end = start + length;
        if at <= start || at >= end {
            return Uuid::nil();
        }
        let (left_len, right_len) = (at - start, end - at);
        let (fi, fo) = (boxtime::fade_in(b, &tc), boxtime::fade_out(b, &tc));
        let fo_curve = b.get(key::FADE_OUT_CURVE).to_int();
        let gain = b.get(key::GAIN).to_double();
        let name = b.get(key::NAME).to_text();
        let src = b.get(key::SOURCE_FILE).to_text();
        let legacy_rate = b.get(key::SOURCE_SAMPLE_RATE).to_double();

        self.graph.begin_transaction();
        boxtime::set_length(&mut self.graph, clip, left_len, &tc);
        boxtime::set_fade_in(&mut self.graph, clip, fi.min(left_len), &tc);
        boxtime::set_fade_out(&mut self.graph, clip, 0, &tc);
        self.graph.set(clip, key::FADE_OUT_XFADE, false);
        let right = self.graph.create_box(types::AUDIO_CLIP);
        let spec = ClipSpec {
            name,
            start: at,
            // A looped clip's right half plays on from the same point of its loop's part.
            offset: self.loop_wrapped_offset(clip, offset + left_len),
            length: right_len,
            gain,
            source_file: src,
            media: String::new(),
        };
        schema::init_clip_box(&mut self.graph, right, &tc, &spec);
        boxtime::set_fade_out(&mut self.graph, right, fo.min(right_len), &tc);
        self.graph.set(right, key::FADE_OUT_CURVE, fo_curve);
        schema::copy_clip_playback(&mut self.graph, clip, right);
        self.remeasure_follow_beats(clip);
        self.remeasure_follow_beats(right);
        // Only an old project's clip carries the legacy per-clip rate; copy it forward only then.
        if legacy_rate > 0.0 {
            self.graph.set(right, key::SOURCE_SAMPLE_RATE, legacy_rate);
        }
        schema::append_child(&mut self.graph, track, key::CLIPS, right);
        self.graph.commit_transaction();
        right
    }

    /// Removes clips, with no transaction of its own. `ripple`: 0 none, 1 each track closes its own
    /// gaps, 2 the union of the removed spans is closed on every track.
    pub fn remove_clips_in_transaction(&mut self, selection: &[Uuid], ripple: i32) {
        let clips = self.unlocked_clips(selection);
        if clips.is_empty() {
            return;
        }
        let tc = self.time_conv();
        let mut per_track: BTreeMap<usize, Vec<Interval>> = BTreeMap::new();
        let mut all: Vec<Interval> = Vec::new();
        for id in &clips {
            if let (Some(idx), Some(b)) = (self.track_index_of_clip(*id), self.graph.get_box(*id)) {
                let st = boxtime::start(b, &tc);
                let iv = (st, st + boxtime::length(b, &tc));
                per_track.entry(idx).or_default().push(iv);
                all.push(iv);
            }
        }
        let tracks = self.tracks();
        let mut affected: Vec<Uuid> = Vec::new();
        for id in &clips {
            if let Some(idx) = self.track_index_of_clip(*id) {
                push_unique(&mut affected, tracks[idx]);
                schema::remove_child(&mut self.graph, tracks[idx], key::CLIPS, *id);
            }
            self.graph.delete_box(*id);
        }
        if ripple == 1 {
            for (idx, ivs) in per_track {
                self.ripple_close_gaps(tracks[idx], ivs);
            }
        } else if ripple == 2 {
            for t in self.tracks() {
                self.ripple_close_gaps(t, all.clone());
                push_unique(&mut affected, t);
            }
        }
        for t in affected {
            self.crossfade_overlaps(t);
        }
    }

    /// The same, as one undo step; the audio stays in the bundle for the undo.
    pub fn remove_clips(&mut self, selection: &[Uuid], ripple: i32) {
        if self.unlocked_clips(selection).is_empty() {
            return;
        }
        self.graph.begin_transaction();
        self.remove_clips_in_transaction(selection, ripple);
        self.graph.commit_transaction();
    }

    /// Shifts every clip on `track` left by the removed time lying wholly before its start, with
    /// overlapping spans merged so they are not counted twice.
    fn ripple_close_gaps(&mut self, track: Uuid, mut removed: Vec<Interval>) {
        if removed.is_empty() || self.graph.get_box(track).is_none() {
            return;
        }
        removed.sort_unstable();
        let mut merged: Vec<Interval> = Vec::new();
        for iv in removed {
            match merged.last_mut() {
                Some(last) if iv.0 <= last.1 => last.1 = last.1.max(iv.1),
                _ => merged.push(iv),
            }
        }
        let tc = self.time_conv();
        let ids = self
            .graph
            .get_box(track)
            .map(|b| schema::child_ids(b, key::CLIPS))
            .unwrap_or_default();
        for c in ids {
            let Some(b) = self.graph.get_box(c) else {
                continue;
            };
            let start = boxtime::start(b, &tc);
            let before: i64 = merged
                .iter()
                .filter(|m| m.1 <= start)
                .map(|m| m.1 - m.0)
                .sum();
            if before > 0 {
                boxtime::set_start(&mut self.graph, c, (start - before).max(0), &tc);
            }
        }
    }

    /// Recomputes the automatic crossfades on a track, inside the caller's open transaction. A
    /// crossfade is the left item's fade-out plus the right item's fade-in over a tail-over-head
    /// overlap; an auto-crossfade fade no longer over an overlap is cleared, so pulling items apart
    /// returns them to their original state; manual fades are untouched. Clips, comp results and
    /// MIDI clips all take part: the overlap is worked out in samples and a MIDI clip's start,
    /// length and fade convert at the edges (its fades are stored in TICKS, under their own keys).
    pub fn crossfade_overlaps(&mut self, track: Uuid) {
        let Some(tb) = self.track_box(track) else {
            return;
        };
        let tc = self.time_conv();
        let sr = self.sample_rate();
        let map = self.tempo_map();
        let tick_to_sample = |t: i64| {
            if sr > 0.0 {
                (map.beat_to_time(ticks_to_beats(t)) * sr) as i64
            } else {
                0
            }
        };
        let sample_to_tick = |n: i64| {
            if sr > 0.0 {
                beats_to_ticks(map.time_to_beat(n as f64 / sr))
            } else {
                0
            }
        };

        struct Item {
            id: Uuid,
            start: i64,
            len: i64,
            midi: bool,
        }
        let mut cs: Vec<Item> = Vec::new();
        for c in schema::child_ids(tb, key::CLIPS) {
            if let Some(b) = self.graph.get_box(c) {
                cs.push(Item {
                    id: c,
                    start: boxtime::start(b, &tc),
                    len: boxtime::length(b, &tc),
                    midi: false,
                });
            }
        }
        for g in schema::child_ids(tb, key::COMP_GROUPS) {
            if let Some(b) = self.graph.get_box(g) {
                cs.push(Item {
                    id: g,
                    start: boxtime::start(b, &tc),
                    len: boxtime::loop_length(b, &tc),
                    midi: false,
                });
            }
        }
        for m in schema::child_ids(tb, key::MIDI_CLIPS) {
            if let Some(b) = self.graph.get_box(m) {
                let at = b.get(key::TIMELINE_TICK).to_int64();
                let st = tick_to_sample(at);
                let en = tick_to_sample(at + b.get(key::WINDOW_LENGTH_TICK).to_int64());
                cs.push(Item {
                    id: m,
                    start: st,
                    len: en - st,
                    midi: true,
                });
            }
        }
        // std::sort in C++ is not stable; equal starts keep their insertion order here.
        cs.sort_by_key(|c| c.start);

        let spans: Vec<(i64, i64)> = cs.iter().map(|c| (c.start, c.len)).collect();
        let (want_in, want_out): (Vec<i64>, Vec<i64>) =
            crate::timeline::auto_crossfades(&spans).into_iter().unzip();

        for (k, c) in cs.iter().enumerate() {
            let Some(b) = self.graph.get_box(c.id) else {
                continue;
            };
            let (out_xf, in_xf) = (
                b.get(key::FADE_OUT_XFADE).to_bool(),
                b.get(key::FADE_IN_XFADE).to_bool(),
            );
            // A MIDI fade converts back as a SPAN measured from where it begins.
            let out_len = if c.midi && want_out[k] >= 0 {
                sample_to_tick(c.start + c.len) - sample_to_tick(c.start + c.len - want_out[k])
            } else {
                want_out[k]
            };
            let in_len = if c.midi && want_in[k] >= 0 {
                sample_to_tick(c.start + want_in[k]) - sample_to_tick(c.start)
            } else {
                want_in[k]
            };
            let write = |g: &mut zonus_box::BoxGraph, out: bool, v: i64| match (c.midi, out) {
                (true, true) => {
                    g.set(c.id, key::FADE_OUT_TICKS, v);
                }
                (true, false) => {
                    g.set(c.id, key::FADE_IN_TICKS, v);
                }
                (false, true) => boxtime::set_fade_out(g, c.id, v, &tc),
                (false, false) => boxtime::set_fade_in(g, c.id, v, &tc),
            };
            if want_out[k] >= 0 {
                write(&mut self.graph, true, out_len);
                self.graph.set(c.id, key::FADE_OUT_XFADE, true);
            } else if out_xf {
                write(&mut self.graph, true, 0);
                self.graph.set(c.id, key::FADE_OUT_XFADE, false);
            }
            if want_in[k] >= 0 {
                write(&mut self.graph, false, in_len);
                self.graph.set(c.id, key::FADE_IN_XFADE, true);
            } else if in_xf {
                write(&mut self.graph, false, 0);
                self.graph.set(c.id, key::FADE_IN_XFADE, false);
            }
        }
    }
}

fn push_unique(v: &mut Vec<Uuid>, id: Uuid) {
    if !v.contains(&id) {
        v.push(id);
    }
}
