//! Editing a comp: takes moved, regions moved, trimmed, grown, split and duplicated, lanes compacted
//! (the graph side of `ProjectCompEdits.cpp`), and the follow-tempo anchors those edits re-capture
//! (from `ProjectTakes.cpp`).
//!
//! A following comp's TAKES are re-measured from the length of their media, which only the runtime
//! knows (P2: `note_media_length`). Without it a take is skipped, as C++ skips a take with no
//! media yet; the region's own anchors are captured either way.

use zonus_box::{Uuid, Value};

use super::Project;
use super::clip_internal::{box_stretch_ratio, read_warp_markers, write_warp_markers};
use crate::boxtime;
use crate::schema::{self, key, types};
use crate::tempo_map::TempoMap;
use crate::timeline::segments_for_region;

/// The shortest region a trim or a split leaves, in samples.
const MIN_REGION: i64 = 64;

impl Project {
    /// The comp group a take belongs to.
    pub fn comp_of_take(&self, take: Uuid) -> Option<Uuid> {
        self.tracks()
            .into_iter()
            .flat_map(|t| self.comp_group_ids(t))
            .find(|cg| self.take_ids(*cg).contains(&take))
    }

    /// The runtime reports a media's length (engine-rate samples), or that it has none.
    pub fn note_media_length(&mut self, media: &str, samples: Option<i64>) {
        match samples {
            Some(n) => {
                self.media_lengths.insert(media.to_string(), n);
            }
            None => {
                self.media_lengths.remove(media);
            }
        }
    }

    /// The length of the media a clip or take box names, 0 when the runtime has not reported one.
    pub fn media_length_of(&self, b: Uuid) -> i64 {
        self.graph
            .get_box(b)
            .map(|bx| bx.get(key::MEDIA).to_text())
            .and_then(|m| self.media_lengths.get(&m).copied())
            .unwrap_or(0)
    }

    /// Where a clip plays its media out, from the source's start: the media length through the
    /// clip's warp, so a stretched clip's is its stretched length; 0 when the runtime has not
    /// reported the media. What a plain clip's window may not run past.
    pub fn played_media_length_of(&self, clip: Uuid) -> i64 {
        let source = self.media_length_of(clip);
        if source <= 0 {
            return 0;
        }
        self.warp_schedule_with_length(clip, source)
            .output_for_source(source)
    }

    /// A take's window in the CLIP's language (start, offset, length) from its box and its media
    /// length; false when the take has no media yet.
    /// Sized by what the take plays (`played_media_length_of`), as `take_window` is.
    fn mirror_take_window(&mut self, take: Uuid, region_start: i64) -> bool {
        let full = self.played_media_length_of(take);
        let Some(b) = self.graph.get_box(take) else {
            return false;
        };
        if full <= 0 {
            return false;
        }
        let tc = self.time_conv();
        let (trim_l, trim_r, slide) = (
            boxtime::trim_l(b, &tc),
            boxtime::trim_r(b, &tc),
            boxtime::slide(b, &tc),
        );
        if full - trim_l - trim_r <= 0 {
            return false;
        }
        boxtime::set_start(&mut self.graph, take, region_start + slide + trim_l, &tc);
        boxtime::set_offset(&mut self.graph, take, trim_l, &tc);
        boxtime::set_length(&mut self.graph, take, full - trim_l - trim_r, &tc);
        true
    }

    /// The take's UNSTRETCHED visible length, off the original media.
    fn take_unstretched_length(&self, take: Uuid) -> i64 {
        let orig = self.media_length_of(take);
        let Some(b) = self.graph.get_box(take) else {
            return 0;
        };
        if orig <= 0 {
            return 0;
        }
        let tc = self.time_conv();
        let ratio = box_stretch_ratio(b).max(1.0e-6);
        let trim_l = (boxtime::trim_l(b, &tc) as f64 / ratio).round() as i64;
        let trim_r = (boxtime::trim_r(b, &tc) as f64 / ratio).round() as i64;
        (orig - trim_l - trim_r).max(0)
    }

    /// Where a following comp and each of its takes sit NOW, in beats: so feeding it straight back
    /// returns everything where it is.
    pub(crate) fn capture_comp_follow_anchors(&mut self, cg: Uuid, map: &TempoMap) -> bool {
        let tc = self.time_conv();
        let sr = tc.rate();
        let Some(b) = self.graph.get_box(cg) else {
            return false;
        };
        if sr <= 0.0 {
            return false;
        }
        let (start, len) = (boxtime::start(b, &tc), boxtime::loop_length(b, &tc));
        if len <= 0 {
            return false;
        }
        let start_beat = map.time_to_beat(start as f64 / sr);
        self.graph.set(cg, key::FOLLOW_START_BEAT, start_beat);
        self.graph.set(
            cg,
            key::FOLLOW_BEATS,
            map.time_to_beat((start + len) as f64 / sr) - start_beat,
        );
        for take in self.take_ids(cg) {
            if !self.graph.contains(take) || !self.mirror_take_window(take, start) {
                continue;
            }
            let Some(tb) = self.graph.get_box(take) else {
                continue;
            };
            let take_start = boxtime::start(tb, &tc) as f64 / sr;
            let beats = self.clip_span_in_beats(tb, map);
            self.graph
                .set(take, key::FOLLOW_START_BEAT, map.time_to_beat(take_start));
            self.graph.set(take, key::FOLLOW_BEATS, beats);
            let orig = self.take_unstretched_length(take);
            boxtime::set_orig_len(&mut self.graph, take, orig, &tc);
        }
        true
    }

    /// Re-reads what a following comp holds constant, after anything that resizes it or a take by
    /// hand: left alone, the geometry and the anchors disagree forever.
    pub(crate) fn recapture_comp_follow_anchors(&mut self, cg: Uuid) {
        if self
            .graph
            .get_box(cg)
            .is_some_and(|b| b.get(key::FOLLOW_TEMPO).to_bool())
        {
            let map = self.tempo_map();
            self.capture_comp_follow_anchors(cg, &map);
        }
    }

    /// A beat is a place on the timeline, so a copy that lands somewhere else forgets its markers'
    /// beats (-1, the lazy capture every older marker gets) rather than carrying the original's.
    pub(super) fn forget_warp_marker_beats(&mut self, b: Uuid) {
        let tc = self.time_conv();
        let Some(bx) = self.graph.get_box(b) else {
            return;
        };
        let mut warp = read_warp_markers(bx, &tc);
        let mut changed = false;
        for m in warp.iter_mut().filter(|m| m.beat >= 0.0) {
            m.beat = -1.0;
            changed = true;
        }
        if changed {
            self.graph
                .set(b, key::WARP_MARKERS, write_warp_markers(&tc, &warp));
        }
    }

    // --- takes -------------------------------------------------------------------------------

    /// A take's slide and trims, as one undo step; a following comp re-measures.
    pub fn set_take_edit(&mut self, take: Uuid, slide: i64, trim_left: i64, trim_right: i64) {
        if !self.graph.contains(take) {
            return;
        }
        let tc = self.time_conv();
        self.graph.begin_transaction();
        boxtime::set_slide(&mut self.graph, take, slide, &tc);
        boxtime::set_trim_l(&mut self.graph, take, trim_left.max(0), &tc);
        boxtime::set_trim_r(&mut self.graph, take, trim_right.max(0), &tc);
        if let Some(cg) = self.comp_of_take(take) {
            self.recapture_comp_follow_anchors(cg);
        }
        self.graph.commit_transaction();
    }

    /// Moves a take to a lane with its slide and trims. Its comp parts follow it to the new lane, and
    /// any lane left empty is compacted away.
    pub fn move_take(
        &mut self,
        take: Uuid,
        lane: i32,
        slide: i64,
        trim_left: i64,
        trim_right: i64,
    ) {
        let Some(b) = self.graph.get_box(take) else {
            return;
        };
        let old_lane = b.get_ref(key::TAKE_LANE).map_or(0, Value::to_int);
        let new_lane = lane.max(0);
        let cg = self.comp_of_take(take);
        let tc = self.time_conv();
        self.graph.begin_transaction();
        self.graph.set(take, key::TAKE_LANE, new_lane);
        boxtime::set_slide(&mut self.graph, take, slide, &tc);
        boxtime::set_trim_l(&mut self.graph, take, trim_left.max(0), &tc);
        boxtime::set_trim_r(&mut self.graph, take, trim_right.max(0), &tc);
        if let Some(cg) = cg.filter(|_| new_lane != old_lane) {
            let mut comps = self.comps(cg);
            let mut changed = false;
            for s in comps
                .iter_mut()
                .flat_map(|c| c.segments.iter_mut())
                .filter(|s| s.lane == old_lane)
            {
                s.lane = new_lane;
                changed = true;
            }
            if changed {
                let active = self
                    .graph
                    .get_box(cg)
                    .map_or(0, |b| b.get(key::ACTIVE_COMP).to_int());
                self.write_comps_raw(cg, &comps, active);
            }
            self.compact_lanes_in_transaction(cg);
        }
        self.graph.commit_transaction();
    }

    /// Removes a take, and its lane if that leaves the lane empty, as one undo step.
    pub fn remove_take(&mut self, cg: Uuid, take: Uuid) {
        if !self.graph.contains(cg) || !self.graph.contains(take) {
            return;
        }
        self.graph.begin_transaction();
        self.remove_take_in_transaction(cg, take);
        self.graph.commit_transaction();
    }

    /// `remove_take` inside a caller's transaction.
    pub(crate) fn remove_take_in_transaction(&mut self, cg: Uuid, take: Uuid) {
        schema::remove_child(&mut self.graph, cg, key::TAKES, take);
        self.graph.delete_box(take);
        self.compact_lanes_in_transaction(cg);
    }

    /// Renumbers the lanes to 0..N-1 with no holes; parts on a dropped lane go, and the active take
    /// follows its lane (or falls back to 0).
    fn compact_lanes_in_transaction(&mut self, cg: Uuid) {
        let takes = self.take_ids(cg);
        let lane_of: Vec<i32> = takes
            .iter()
            .enumerate()
            .map(|(i, t)| {
                self.graph
                    .get_box(*t)
                    .and_then(|b| b.get_ref(key::TAKE_LANE))
                    .map_or(i as i32, Value::to_int)
            })
            .collect();
        let Some(&max_lane) = lane_of.iter().max() else {
            return;
        };
        if max_lane < 0 {
            return;
        }
        let mut used = vec![false; max_lane as usize + 1];
        for l in lane_of.iter().filter(|l| **l >= 0) {
            used[*l as usize] = true;
        }
        let mut remap = vec![-1i32; max_lane as usize + 1];
        let (mut next, mut gap) = (0, false);
        for l in 0..=max_lane {
            if used[l as usize] {
                if next != l {
                    gap = true;
                }
                remap[l as usize] = next;
                next += 1;
            }
        }
        if !gap {
            return;
        }
        for (i, t) in takes.iter().enumerate() {
            if self.graph.contains(*t) {
                let l = lane_of[i];
                let to = if l >= 0 { remap[l as usize] } else { -1 };
                self.graph.set(*t, key::TAKE_LANE, to);
            }
        }
        let mut comps = self.comps(cg);
        for c in &mut comps {
            c.segments = c
                .segments
                .iter()
                .filter(|s| s.lane >= 0 && s.lane <= max_lane && remap[s.lane as usize] >= 0)
                .map(|s| crate::timeline::CompSegment {
                    lane: remap[s.lane as usize],
                    ..*s
                })
                .collect();
        }
        let active = self
            .graph
            .get_box(cg)
            .map_or(0, |b| b.get(key::ACTIVE_COMP).to_int());
        self.write_comps_raw(cg, &comps, active);
        let al = self.active_take(cg);
        let to = if al >= 0 && al <= max_lane && remap[al as usize] >= 0 {
            remap[al as usize]
        } else {
            0
        };
        self.graph.set(cg, key::ACTIVE_TAKE, to);
    }

    // --- regions -------------------------------------------------------------------------------

    /// Moves one comp group by `delta` samples and `lane_delta` view rows, shifting its segments and
    /// re-parenting it; no transaction of its own.
    pub fn move_comp_in_transaction(
        &mut self,
        cg: Uuid,
        delta: i64,
        lane_delta: i64,
        order: &[usize],
    ) {
        let Some(b) = self.graph.get_box(cg) else {
            return;
        };
        let tc = self.time_conv();
        let old_start = boxtime::start(b, &tc);
        let new_start = (old_start + delta).max(0);
        let d = new_start - old_start;
        let src = self.track_index_of_comp(cg);
        let dst = src.map(|s| self.lane_target(order, s, lane_delta));
        if d == 0 && dst == src {
            return;
        }
        let mut comps = self.comps(cg);
        if d != 0 {
            for s in comps.iter_mut().flat_map(|c| c.segments.iter_mut()) {
                s.from += d;
                s.to += d;
            }
            boxtime::set_start(&mut self.graph, cg, new_start, &tc);
        }
        let active = self
            .graph
            .get_box(cg)
            .map_or(0, |b| b.get(key::ACTIVE_COMP).to_int());
        self.write_comps_raw(cg, &comps, active);
        let tracks = self.tracks();
        if let (Some(s), Some(t)) = (src, dst)
            && s != t
        {
            schema::remove_child(&mut self.graph, tracks[s], key::COMP_GROUPS, cg);
            schema::append_child(&mut self.graph, tracks[t], key::COMP_GROUPS, cg);
        }
        if let Some(s) = src {
            self.crossfade_overlaps(tracks[s]);
        }
        if let Some(t) = dst.filter(|_| dst != src) {
            self.crossfade_overlaps(tracks[t]);
        }
    }

    pub fn move_comp(&mut self, cg: Uuid, delta: i64, lane_delta: i64, order: &[usize]) {
        self.graph.begin_transaction();
        self.move_comp_in_transaction(cg, delta, lane_delta, order);
        self.graph.commit_transaction();
    }

    /// All selected comps shift together, one undo step.
    pub fn move_comps(&mut self, cgs: &[Uuid], delta: i64, lane_delta: i64, order: &[usize]) {
        if (delta == 0 && lane_delta == 0) || cgs.is_empty() {
            return;
        }
        self.graph.begin_transaction();
        for cg in cgs {
            self.move_comp_in_transaction(*cg, delta, lane_delta, order);
        }
        self.graph.commit_transaction();
    }

    /// Clips, comps and MIDI clips (placed where the drag put them) shift together, one undo step.
    pub fn move_selection(
        &mut self,
        clips: &[Uuid],
        cgs: &[Uuid],
        delta: i64,
        lane_delta: i64,
        order: &[usize],
        midi: &[super::MidiClipPlacement],
    ) {
        if (delta == 0 && lane_delta == 0)
            || (clips.is_empty() && cgs.is_empty() && midi.is_empty())
        {
            return;
        }
        self.graph.begin_transaction();
        self.move_clips_in_transaction(clips, delta, lane_delta, order);
        for cg in cgs {
            self.move_comp_in_transaction(*cg, delta, lane_delta, order);
        }
        self.place_midi_clips_in_transaction(midi);
        self.graph.commit_transaction();
    }

    /// A mixed clip and comp selection deleted as one undo step; ripple applies to the clips.
    pub fn remove_selection(&mut self, clips: &[Uuid], cgs: &[Uuid], ripple: i32) {
        if clips.is_empty() && cgs.is_empty() {
            return;
        }
        self.graph.begin_transaction();
        self.remove_clips_in_transaction(clips, ripple);
        self.remove_comp_groups_in_transaction(cgs);
        self.graph.commit_transaction();
    }

    /// Resizes the region window by one edge; the takes and the comped audio stay put in absolute
    /// time (a left trim compensates every take's slide). Each comp map is re-tiled onto the new
    /// window with gaps filled by the active take. No transaction of its own.
    fn trim_comp_in_transaction(&mut self, cg: Uuid, edge_delta: i64, left: bool) {
        let Some(b) = self.graph.get_box(cg) else {
            return;
        };
        if edge_delta == 0 {
            return;
        }
        let tc = self.time_conv();
        let (old_start, old_len) = (boxtime::start(b, &tc), boxtime::loop_length(b, &tc));
        let old_end = old_start + old_len;
        let (mut new_start, mut new_end) = (old_start, old_end);
        if left {
            // The low bound wins where the two cross.
            let (hi, v) = (old_end - MIN_REGION, old_start + edge_delta);
            new_start = if v < 0 {
                0
            } else if hi < v {
                hi
            } else {
                v
            };
        } else {
            new_end = (old_end + edge_delta).max(old_start + MIN_REGION);
        }
        let d = if left {
            new_start - old_start
        } else {
            new_end - old_end
        };
        if d == 0 {
            return;
        }
        let active_lane = self.active_take(cg);
        let mut comps = self.comps(cg);
        for c in &mut comps {
            c.segments = segments_for_region(&c.segments, new_start, new_end, active_lane);
        }
        if left {
            boxtime::set_start(&mut self.graph, cg, new_start, &tc);
            for take in self.take_ids(cg) {
                if let Some(tb) = self.graph.get_box(take) {
                    let s = boxtime::slide(tb, &tc);
                    boxtime::set_slide(&mut self.graph, take, s - d, &tc);
                }
            }
        }
        boxtime::set_loop_length(&mut self.graph, cg, new_end - new_start, &tc);
        let active = self
            .graph
            .get_box(cg)
            .map_or(0, |b| b.get(key::ACTIVE_COMP).to_int());
        self.write_comps_raw(cg, &comps, active);
        self.recapture_comp_follow_anchors(cg);
        if let Some(i) = self.track_index_of_comp(cg) {
            let t = self.tracks()[i];
            self.crossfade_overlaps(t);
        }
    }

    pub fn trim_comp(&mut self, cg: Uuid, edge_delta: i64, left: bool) {
        self.graph.begin_transaction();
        self.trim_comp_in_transaction(cg, edge_delta, left);
        self.graph.commit_transaction();
    }

    /// Grows the region to cover `[start, end)`, keeping existing takes in place, one undo step.
    pub fn grow_comp_region(&mut self, cg: Uuid, start: i64, end: i64) {
        let Some(b) = self.graph.get_box(cg) else {
            return;
        };
        let tc = self.time_conv();
        let old_start = boxtime::start(b, &tc);
        let old_end = old_start + boxtime::loop_length(b, &tc);
        let (s, e) = (old_start.min(start), old_end.max(end));
        if s == old_start && e == old_end {
            return;
        }
        let d = old_start - s;
        let active_lane = self.active_take(cg);
        let mut comps = self.comps(cg);
        for c in &mut comps {
            c.segments = segments_for_region(&c.segments, s, e, active_lane);
        }
        self.graph.begin_transaction();
        boxtime::set_start(&mut self.graph, cg, s, &tc);
        boxtime::set_loop_length(&mut self.graph, cg, e - s, &tc);
        if d != 0 {
            for take in self.take_ids(cg) {
                if let Some(tb) = self.graph.get_box(take) {
                    let sl = boxtime::slide(tb, &tc);
                    boxtime::set_slide(&mut self.graph, take, sl + d, &tc);
                }
            }
        }
        self.recapture_comp_follow_anchors(cg);
        let active = self
            .graph
            .get_box(cg)
            .map_or(0, |b| b.get(key::ACTIVE_COMP).to_int());
        self.write_comps_raw(cg, &comps, active);
        self.graph.commit_transaction();
    }

    /// Copies a comp group to `new_start` on the same track: its comps shifted, its result settings,
    /// and every take's box (media and playback included) so the copies play the originals' audio.
    /// Anchors move by the beats between the two regions. No transaction of its own.
    pub fn duplicate_comp_group_in_transaction(&mut self, cg: Uuid, new_start: i64) -> Uuid {
        let (Some(src), Some(ti)) = (
            self.graph.get_box(cg).cloned(),
            self.track_index_of_comp(cg),
        ) else {
            return Uuid::nil();
        };
        let track = self.tracks()[ti];
        let tc = self.time_conv();
        let src_start = boxtime::start(&src, &tc);
        let loop_len = boxtime::loop_length(&src, &tc);
        let delta = new_start - src_start;
        let mut comps = self.comps(cg);
        for s in comps.iter_mut().flat_map(|c| c.segments.iter_mut()) {
            s.from += delta;
            s.to += delta;
        }
        let sr = tc.rate();
        let map = self.tempo_map();
        let beat_shift = if sr > 0.0 {
            map.time_to_beat(new_start as f64 / sr) - map.time_to_beat(src_start as f64 / sr)
        } else {
            0.0
        };

        let ncg = self.graph.create_box(types::COMP_GROUP);
        boxtime::set_start(&mut self.graph, ncg, new_start, &tc);
        boxtime::set_loop_length(&mut self.graph, ncg, loop_len, &tc);
        self.graph
            .set(ncg, key::ACTIVE_TAKE, src.get(key::ACTIVE_TAKE));
        self.graph
            .set(ncg, key::COMP_EXPANDED, src.get(key::COMP_EXPANDED));
        self.graph.set(ncg, key::TAKES, Vec::<Value>::new());
        for k in [
            key::FADE_IN_SEC,
            key::FADE_OUT_SEC,
            key::FADE_IN_CURVE,
            key::FADE_OUT_CURVE,
            key::GAIN,
            key::COLOUR,
            key::FOLLOW_TEMPO,
            key::FOLLOW_BEATS,
        ] {
            if let Some(v) = src.get_ref(k) {
                self.graph.set(ncg, k, v.clone());
            }
        }
        if let Some(v) = src.get_ref(key::FOLLOW_START_BEAT) {
            self.graph
                .set(ncg, key::FOLLOW_START_BEAT, v.to_double() + beat_shift);
        }
        self.write_comps_raw(ncg, &comps, src.get(key::ACTIVE_COMP).to_int());
        schema::append_child(&mut self.graph, track, key::COMP_GROUPS, ncg);

        for tid in self.take_ids(cg) {
            let Some(stb) = self.graph.get_box(tid).cloned() else {
                continue;
            };
            let nt = self.graph.create_box(types::AUDIO_CLIP);
            for k in [
                key::NAME,
                key::OFFSET_SEC,
                key::LENGTH_SEC,
                key::GAIN,
                key::RATING,
                key::TAKE_LANE,
                key::TAKE_SLIDE_SEC,
                key::TAKE_TRIM_L_SEC,
                key::TAKE_TRIM_R_SEC,
                key::SOURCE_FILE,
                key::FOLLOW_ORIG_LEN_SEC,
            ] {
                if let Some(v) = stb.get_ref(k) {
                    self.graph.set(nt, k, v.clone());
                }
            }
            schema::copy_clip_playback(&mut self.graph, tid, nt);
            if let Some(v) = stb.get_ref(key::FOLLOW_START_BEAT) {
                self.graph
                    .set(nt, key::FOLLOW_START_BEAT, v.to_double() + beat_shift);
            }
            // A following take is windowed in the clip's language, its start absolute and moving
            // with the region; any other take is placed by the comp group.
            let start = if stb.get(key::FOLLOW_TEMPO).to_bool() {
                boxtime::start(&stb, &tc) + delta
            } else {
                0
            };
            boxtime::set_start(&mut self.graph, nt, start, &tc);
            if delta != 0 {
                self.forget_warp_marker_beats(nt);
            }
            schema::append_child(&mut self.graph, ncg, key::TAKES, nt);
        }
        self.crossfade_overlaps(track);
        ncg
    }

    /// Each comp copied back to back after itself, one undo step.
    pub fn duplicate_comps(&mut self, cgs: &[Uuid]) -> Vec<Uuid> {
        if cgs.is_empty() {
            return Vec::new();
        }
        self.graph.begin_transaction();
        let created = self.duplicate_comps_in_transaction(cgs);
        self.graph.commit_transaction();
        created
    }

    fn duplicate_comps_in_transaction(&mut self, cgs: &[Uuid]) -> Vec<Uuid> {
        let tc = self.time_conv();
        let mut created = Vec::new();
        for cg in cgs {
            let at = self
                .graph
                .get_box(*cg)
                .map_or(0, |b| boxtime::start(b, &tc) + boxtime::loop_length(b, &tc));
            let n = self.duplicate_comp_group_in_transaction(*cg, at);
            if !n.is_nil() {
                created.push(n);
            }
        }
        created
    }

    /// A mixed clip and comp selection, each item copied back to back after itself, as one undo
    /// step (`duplicateSelection`): the copies, clips and comps.
    pub fn duplicate_selection(&mut self, clips: &[Uuid], cgs: &[Uuid]) -> (Vec<Uuid>, Vec<Uuid>) {
        if clips.is_empty() && cgs.is_empty() {
            return (Vec::new(), Vec::new());
        }
        self.graph.begin_transaction();
        let made_clips = self.duplicate_clips_in_transaction(clips);
        let made_comps = self.duplicate_comps_in_transaction(cgs);
        self.graph.commit_transaction();
        (made_clips, made_comps)
    }

    /// Cuts a region in two, each side keeping a usable window: an in-place copy, then both halves
    /// trimmed, as one undo step. Returns the right half.
    pub fn split_comp(&mut self, cg: Uuid, at: i64) -> Uuid {
        let Some(b) = self.graph.get_box(cg) else {
            return Uuid::nil();
        };
        let tc = self.time_conv();
        let start = boxtime::start(b, &tc);
        let end = start + boxtime::loop_length(b, &tc);
        if at <= start + MIN_REGION || at >= end - MIN_REGION {
            return Uuid::nil();
        }
        self.graph.begin_transaction();
        let right = self.duplicate_comp_group_in_transaction(cg, start);
        if !right.is_nil() {
            self.trim_comp_in_transaction(cg, at - end, false);
            self.trim_comp_in_transaction(right, at - start, true);
        }
        self.graph.commit_transaction();
        right
    }

    /// The comp group a recording into `[loop_start, loop_start + loop_len)` lands in: `mode` 0 the
    /// exact region, 1 a selected comp, otherwise any overlapping one.
    pub fn record_target_comp(
        &self,
        track: Uuid,
        loop_start: i64,
        loop_len: i64,
        mode: i32,
        selected: &[Uuid],
    ) -> Uuid {
        let tc = self.time_conv();
        let loop_end = loop_start + loop_len;
        for cg in self.comp_group_ids(track) {
            let Some(b) = self.graph.get_box(cg) else {
                continue;
            };
            let cs = boxtime::start(b, &tc);
            let ce = cs + boxtime::loop_length(b, &tc);
            let hit = match mode {
                0 => cs == loop_start && ce == loop_end,
                1 => selected.contains(&cg),
                _ => loop_start < ce && cs < loop_end,
            };
            if hit {
                return cg;
            }
        }
        Uuid::nil()
    }
}
