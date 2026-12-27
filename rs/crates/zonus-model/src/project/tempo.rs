//! The tempo map as edited (the tempo half of `ProjectTempo.cpp`) and what follows it: every
//! following comp re-stretched inside the same step (`updateFollowTempoComps` of `ProjectTakes.cpp`).
//! The meter map and the grid-snapping edits are in `meter.rs`.

use std::collections::BTreeSet;

use zonus_box::Uuid;

use super::Project;
use super::clip_internal::{apply_stretch_ratio_to_box, box_stretch_ratio};
use crate::boxtime;
use crate::schema::{self, key};
use crate::tempo_map::TempoMap;
use crate::timeline::TempoPoint;

impl Project {
    /// The starting tempo.
    pub fn tempo(&self) -> f64 {
        self.tempo_map().points()[0].bpm
    }

    pub fn grid_beat_offset(&self) -> f64 {
        self.root_value(key::GRID_BEAT_OFFSET).to_double()
    }

    /// Replaces the tempo points (sorted, clamped, at least one), keeps the legacy scalar in sync,
    /// and re-stretches every following clip and comp, all ONE undo step: a tempo change and the
    /// clips that followed it cannot be undone apart. Against the canonical map, not the cached one,
    /// which only moves on the sync after the commit.
    pub fn set_tempo_points(&mut self, points: Vec<TempoPoint>) {
        if self.root_box().is_none() {
            return;
        }
        let offset = self.grid_beat_offset();
        let canonical = TempoMap::new(points).with_beat_offset(offset);
        let before = TempoMap::new(self.tempo_map().points().to_vec()).with_beat_offset(offset);
        let root = self.root;
        self.graph.begin_transaction();
        self.graph.set(
            root,
            key::TEMPO_POINTS,
            schema::tempo_points_to_value(canonical.points()),
        );
        self.graph.set(root, key::TEMPO, canonical.points()[0].bpm);
        self.update_follow_tempo_clips(&before, &canonical);
        self.update_follow_tempo_comps(&before, &canonical);
        self.graph.commit_transaction();
    }

    /// Slides the whole grid ("Align Bars to Playhead"), and every stored beat with it, one step.
    pub fn set_grid_beat_offset(&mut self, offset: f64) {
        if self.root_box().is_none() {
            return;
        }
        let root = self.root;
        self.graph.begin_transaction();
        let shift = offset - self.grid_beat_offset();
        self.graph.set(root, key::GRID_BEAT_OFFSET, offset);
        self.shift_follow_tempo_beats(shift);
        self.graph.commit_transaction();
    }

    /// The starting tempo; later points keep theirs.
    pub fn set_tempo(&mut self, bpm: f64) {
        let mut points = self.tempo_map().points().to_vec();
        points[0].bpm = bpm;
        self.set_tempo_points(points);
    }

    /// The tempo at a point's own beat (no grid offset).
    pub fn tempo_at_point_beat(&self, beat: f64) -> f64 {
        let m = self.tempo_map();
        m.tempo_at(m.grid_beat_for_point_beat(beat))
    }

    /// A point at `beat`, or that point updated when one is already there.
    pub fn add_tempo_point(&mut self, beat: f64, bpm: f64, ramp: bool) {
        let mut points = self.tempo_map().points().to_vec();
        match points.iter_mut().find(|p| (p.beat - beat).abs() < 1.0e-9) {
            Some(p) => {
                p.bpm = bpm;
                p.ramp = ramp;
            }
            None => points.push(TempoPoint { beat, bpm, ramp }),
        }
        self.set_tempo_points(points);
    }

    /// A point at a time, carrying the tempo in force there, in the shape of the segment it lands
    /// in, so the curve does not move.
    pub fn add_tempo_point_at_time(&mut self, seconds: f64) {
        let m = self.tempo_map();
        let beat = m.point_beat_for_grid_beat(m.time_to_beat(seconds));
        let ramp = m
            .points()
            .iter()
            .find(|p| p.beat >= beat - 1.0e-9)
            .is_some_and(|p| p.ramp);
        self.add_tempo_point(beat, self.tempo_at_point_beat(beat), ramp);
    }

    /// Detected points that start after zero hold the tempo the clip implies up to the first one.
    pub fn set_tempo_points_from_clip(
        &mut self,
        mut points: Vec<TempoPoint>,
        first_point_seconds: f64,
    ) {
        if points.first().is_some_and(|p| p.beat > 1.0e-6) && first_point_seconds > 1.0e-6 {
            let hold = points[0].beat * 60.0 / first_point_seconds;
            points[0].ramp = false;
            points.insert(
                0,
                TempoPoint {
                    beat: 0.0,
                    bpm: hold,
                    ramp: true,
                },
            );
        }
        self.set_tempo_points(points);
    }

    pub fn set_tempo_points_from_grid_beats(
        &mut self,
        mut points: Vec<TempoPoint>,
        first_point_seconds: f64,
    ) {
        let m = self.tempo_map();
        for p in &mut points {
            p.beat = m.point_beat_for_grid_beat(p.beat);
        }
        self.set_tempo_points_from_clip(points, first_point_seconds);
    }

    fn edit_point(&mut self, index: i32, f: impl FnOnce(&mut TempoPoint)) {
        let mut points = self.tempo_map().points().to_vec();
        if index < 0 || index as usize >= points.len() {
            return;
        }
        f(&mut points[index as usize]);
        self.set_tempo_points(points);
    }

    /// Point 0 is the fixed start anchor and at least one point stays.
    pub fn remove_tempo_point(&mut self, index: i32) {
        let mut points = self.tempo_map().points().to_vec();
        if index <= 0 || index as usize >= points.len() || points.len() <= 1 {
            return;
        }
        points.remove(index as usize);
        self.set_tempo_points(points);
    }

    pub fn set_tempo_point_bpm(&mut self, index: i32, bpm: f64) {
        self.edit_point(index, |p| p.bpm = bpm);
    }

    pub fn set_tempo_point_ramp(&mut self, index: i32, ramp: bool) {
        self.edit_point(index, |p| p.ramp = ramp);
    }

    /// Keeps the point's ramp or jump.
    pub fn move_tempo_point(&mut self, index: i32, beat: f64, bpm: f64) {
        self.edit_point(index, |p| {
            p.beat = beat;
            p.bpm = bpm;
        });
    }

    pub fn set_tempo_point(&mut self, index: i32, beat: f64, bpm: f64, ramp: bool) {
        self.edit_point(index, |p| *p = TempoPoint { beat, bpm, ramp });
    }

    /// Point 0, the anchor, is never removed even when selected.
    pub fn remove_tempo_points(&mut self, indices: &[i32]) {
        let points = self.tempo_map().points().to_vec();
        let mut remove: BTreeSet<i32> = indices.iter().copied().collect();
        remove.remove(&0);
        let mut kept: Vec<TempoPoint> = points
            .iter()
            .enumerate()
            .filter(|(i, _)| !remove.contains(&(*i as i32)))
            .map(|(_, p)| *p)
            .collect();
        if kept.is_empty() {
            kept.push(points[0]);
        }
        self.set_tempo_points(kept);
    }

    /// Beat and tempo nudged for several points; the anchor's beat never moves.
    pub fn move_tempo_points(&mut self, indices: &[i32], beat_delta: f64, bpm_delta: f64) {
        let mut points = self.tempo_map().points().to_vec();
        let mut changed = false;
        for &i in indices {
            let Some(p) = usize::try_from(i).ok().and_then(|i| points.get_mut(i)) else {
                continue;
            };
            if i > 0 && beat_delta != 0.0 {
                p.beat += beat_delta;
                changed = true;
            }
            if bpm_delta != 0.0 {
                p.bpm += bpm_delta;
                changed = true;
            }
        }
        if changed {
            self.set_tempo_points(points);
        }
    }

    /// Every selected point to their average tempo; needs two.
    pub fn average_tempo_points_bpm(&mut self, indices: &[i32]) {
        let mut points = self.tempo_map().points().to_vec();
        let valid: Vec<usize> = indices
            .iter()
            .filter_map(|&i| usize::try_from(i).ok())
            .filter(|&i| i < points.len())
            .collect();
        if valid.len() < 2 {
            return;
        }
        let avg = valid.iter().map(|&i| points[i].bpm).sum::<f64>() / valid.len() as f64;
        for i in valid {
            points[i].bpm = avg;
        }
        self.set_tempo_points(points);
    }

    /// Several points into one at their mean beat (the anchor's, when it is among them) and mean
    /// tempo, with the earliest's ramp; needs two.
    pub fn merge_tempo_points(&mut self, indices: &[i32]) {
        let points = self.tempo_map().points().to_vec();
        let sel: BTreeSet<usize> = indices
            .iter()
            .filter_map(|&i| usize::try_from(i).ok())
            .filter(|&i| i < points.len())
            .collect();
        if sel.len() < 2 {
            return;
        }
        let n = sel.len() as f64;
        let beat_sum: f64 = sel.iter().map(|&i| points[i].beat).sum();
        let bpm_sum: f64 = sel.iter().map(|&i| points[i].bpm).sum();
        let beat = if sel.contains(&0) {
            points[0].beat
        } else {
            beat_sum / n
        };
        let merged = TempoPoint {
            beat,
            bpm: bpm_sum / n,
            ramp: points[*sel.iter().next().unwrap()].ramp,
        };
        let mut kept = Vec::new();
        let mut inserted = false;
        for (i, p) in points.iter().enumerate() {
            if !sel.contains(&i) {
                kept.push(*p);
            } else if !inserted {
                kept.push(merged);
                inserted = true;
            }
        }
        self.set_tempo_points(kept);
    }

    // --- following comps ---------------------------------------------------------------------

    /// Follow-tempo on a comp: its anchors captured now, one step.
    pub fn set_comp_follow_tempo(&mut self, cg: Uuid, follow: bool) -> Result<(), String> {
        if !self.graph.contains(cg) {
            return Err("there is no such comp".into());
        }
        if !follow {
            self.graph.transaction(|g| {
                g.set(cg, key::FOLLOW_TEMPO, false);
            });
            return Ok(());
        }
        if self.is_clip_edit_locked(cg) {
            return Err("the track is frozen - unfreeze it first".into());
        }
        if self.take_ids(cg).is_empty() {
            return Err("this comp has no takes to stretch".into());
        }
        let map = self.tempo_map();
        self.graph.begin_transaction();
        self.graph.set(cg, key::FOLLOW_TEMPO, true);
        let ok = self.capture_comp_follow_anchors(cg, &map);
        self.graph.commit_transaction();
        if ok {
            Ok(())
        } else {
            Err("this comp covers no time on the grid".into())
        }
    }

    /// Every following comp for a tempo change: the region's length follows its beats (its START
    /// does not move), each take is re-windowed, re-stretched and re-warped like a clip, and every
    /// comp map's boundaries move to where their beats now fall.
    pub(crate) fn update_follow_tempo_comps(&mut self, before: &TempoMap, map: &TempoMap) -> bool {
        let tc = self.time_conv();
        let sr = tc.rate();
        if sr <= 0.0 {
            return false;
        }
        let mut any = false;
        for t in self.tracks() {
            let groups = self
                .graph
                .get_box(t)
                .map(|tb| schema::child_ids(tb, key::COMP_GROUPS))
                .unwrap_or_default();
            for cg in groups {
                if !self
                    .graph
                    .get_box(cg)
                    .is_some_and(|b| b.get(key::FOLLOW_TEMPO).to_bool())
                    || self.is_clip_edit_locked(cg)
                {
                    continue;
                }
                if self
                    .graph
                    .get_box(cg)
                    .is_some_and(|b| !b.has(key::FOLLOW_BEATS))
                {
                    self.capture_comp_follow_anchors(cg, before);
                }
                let Some(b) = self.graph.get_box(cg) else {
                    continue;
                };
                let region_start = boxtime::start(b, &tc);
                let start_beat = b.get(key::FOLLOW_START_BEAT).to_double();
                let beats = b.get(key::FOLLOW_BEATS).to_double();
                if beats <= 0.0 {
                    continue;
                }
                let old_base = before.beat_to_time(start_beat);
                let new_base = map.beat_to_time(start_beat);
                let at_beat = |beat: f64| {
                    region_start + ((map.beat_to_time(beat) - new_base) * sr).round() as i64
                };
                let new_len = at_beat(start_beat + beats) - region_start;
                if new_len > 0 && new_len != boxtime::loop_length(b, &tc) {
                    boxtime::set_loop_length(&mut self.graph, cg, new_len, &tc);
                    any = true;
                }
                for take in self.take_ids(cg) {
                    let orig_full = self.media_length_of(take);
                    let Some(tb) = self.graph.get_box(take) else {
                        continue;
                    };
                    if orig_full <= 0 || !tb.has(key::FOLLOW_START_BEAT) {
                        continue;
                    }
                    let t_start_beat = tb.get(key::FOLLOW_START_BEAT).to_double();
                    let old_ratio = box_stretch_ratio(tb).max(1.0e-6);
                    // What it plays now, through its warp, before anything restretches it.
                    let full_now = self.played_media_length_of(take);
                    let (trim_l0, trim_r0) = (boxtime::trim_l(tb, &tc), boxtime::trim_r(tb, &tc));
                    if full_now - trim_l0 - trim_r0 <= 0 {
                        continue;
                    }
                    boxtime::set_start(&mut self.graph, take, at_beat(t_start_beat), &tc);
                    boxtime::set_offset(&mut self.graph, take, trim_l0, &tc);
                    boxtime::set_length(&mut self.graph, take, full_now - trim_l0 - trim_r0, &tc);
                    self.graph.set(take, key::FOLLOW_TEMPO, true);
                    if self
                        .graph
                        .get_box(take)
                        .is_some_and(|b| !b.has(key::FOLLOW_BEATS))
                    {
                        let captured = self
                            .graph
                            .get_box(take)
                            .map_or(0.0, |b| self.clip_span_in_beats(b, before));
                        if captured > 0.0 {
                            self.graph.set(take, key::FOLLOW_BEATS, captured);
                        }
                    }
                    self.capture_manual_warp_beats(take, before);
                    let anchors = self
                        .graph
                        .get_box(take)
                        .map(|b| self.capture_follow_tempo_anchors(b, before, map))
                        .unwrap_or_default();
                    let wanted = self
                        .graph
                        .get_box(take)
                        .map_or(0.0, |b| self.follow_tempo_ratio_for(b, map));
                    if wanted > 0.0 {
                        any = apply_stretch_ratio_to_box(&mut self.graph, take, &tc, wanted) || any;
                    }
                    any = self.rebuild_follow_tempo_warp(take, map, &anchors) || any;
                    let Some(tb) = self.graph.get_box(take) else {
                        continue;
                    };
                    let rescale = box_stretch_ratio(tb).max(1.0e-6) / old_ratio;
                    let trim_l = boxtime::offset(tb, &tc); // already scaled
                    let trim_r = (trim_r0 as f64 * rescale).round() as i64;
                    let start = boxtime::start(tb, &tc);
                    boxtime::set_trim_l(&mut self.graph, take, trim_l, &tc);
                    boxtime::set_trim_r(&mut self.graph, take, trim_r, &tc);
                    boxtime::set_slide(&mut self.graph, take, start - region_start - trim_l, &tc);
                    any = true;
                }
                let mut comps = self.comps(cg);
                let mut spliced = false;
                for s in comps.iter_mut().flat_map(|c| c.segments.iter_mut()) {
                    let rebase = |at: i64| {
                        at_beat(before.time_to_beat(old_base + (at - region_start) as f64 / sr))
                    };
                    let (from, to) = (rebase(s.from), rebase(s.to));
                    if from != s.from || to != s.to {
                        s.from = from;
                        s.to = to;
                        spliced = true;
                    }
                }
                if spliced {
                    let active = self
                        .graph
                        .get_box(cg)
                        .map_or(0, |b| b.get(key::ACTIVE_COMP).to_int());
                    self.write_comps_raw(cg, &comps, active);
                    any = true;
                }
            }
        }
        any
    }
}
