//! Comp groups (take folders) and their comps: the graph side of `ProjectComps.cpp`.
//!
//! A comp group is a region on a track holding takes (audio-clip boxes on lanes) and A/B/C comps,
//! each a map of segments saying which lane plays where. Flattening renders audio and comes with the
//! engine.

use zonus_box::Uuid;

use super::Project;
use super::track_props::trimmed;
use crate::boxtime;
use crate::schema::{self, TakeSpec, key, types};
use crate::timeline::{Comp, CompSegment, FadeCurve};

impl Project {
    pub fn comp_group_ids(&self, track: Uuid) -> Vec<Uuid> {
        self.track_box(track)
            .map(|b| schema::child_ids(b, key::COMP_GROUPS))
            .unwrap_or_default()
    }

    /// The index in `tracks()` of the track holding the comp group.
    pub fn track_index_of_comp(&self, comp_group: Uuid) -> Option<usize> {
        self.tracks()
            .iter()
            .position(|t| self.comp_group_ids(*t).contains(&comp_group))
    }

    /// Adds a comp group with one empty comp, whose crossfade is the project's setting, as one
    /// undo step.
    pub fn add_comp_group(&mut self, track: Uuid, start: i64, loop_length: i64) -> Uuid {
        if self.track_box(track).is_none() {
            return Uuid::nil();
        }
        let xf = super::comp_xfade_samples(self.comp_xfade_ms(), self.sample_rate());
        let tc = self.time_conv();
        schema::add_comp_group(&mut self.graph, track, &tc, start, loop_length, xf)
    }

    /// Adds a take, as one undo step. A negative lane means a new lane of its own.
    pub fn add_take(
        &mut self,
        comp_group: Uuid,
        source_file: &str,
        offset: i64,
        length: i64,
        name: &str,
        lane: i32,
    ) -> Uuid {
        if !self.graph.contains(comp_group) {
            return Uuid::nil();
        }
        let lane = if lane < 0 {
            self.take_ids(comp_group).len() as i32
        } else {
            lane
        };
        let tc = self.time_conv();
        let spec = TakeSpec {
            name: name.into(),
            offset,
            length,
            source_file: source_file.into(),
            lane,
            media: String::new(),
        };
        schema::add_take(&mut self.graph, comp_group, &tc, &spec)
    }

    /// A recording as a take of `comp_group` (C++ `addRecordedTake`, `insertTakeInternal` with
    /// `deriveTakeWindow`): its slide and trims are set against the comp's region so it plays
    /// `[start, start + length)` from `offset` into its media -- inside a region it was appended to
    /// as well as at its start. Gain 1, no fades, as a recording is. One undo step; nil when there
    /// is no such comp group.
    pub fn add_recorded_take(&mut self, comp_group: Uuid, spec: &RecordedTakeSpec) -> Uuid {
        let Some(cg) = self.graph.get_box(comp_group) else {
            return Uuid::nil();
        };
        let tc = self.time_conv();
        let region_start = boxtime::start(cg, &tc);
        // The window as `deriveTakeWindow` reads it off the carved clip: the offset is the left
        // trim, what follows the visible length in the file is the right one.
        let full = spec.media_length.max(0);
        let trim_l = spec.offset.clamp(0, full);
        let length = spec.length.clamp(0, full - trim_l);
        let trim_r = (full - trim_l - length).max(0);
        let slide = spec.start - region_start - trim_l;
        self.note_media_length(&spec.media, Some(full));

        self.graph.begin_transaction();
        let g = &mut self.graph;
        let take = g.create_box(types::AUDIO_CLIP);
        g.set(take, key::NAME, spec.name.as_str());
        boxtime::set_start(g, take, 0, &tc);
        boxtime::set_offset(g, take, trim_l, &tc);
        boxtime::set_length(g, take, length, &tc);
        g.set(take, key::GAIN, 1.0);
        g.set(take, key::RATING, 0);
        g.set(take, key::TAKE_LANE, spec.lane.max(0));
        boxtime::set_slide(g, take, slide, &tc);
        boxtime::set_trim_l(g, take, trim_l, &tc);
        boxtime::set_trim_r(g, take, trim_r, &tc);
        boxtime::set_fade_in(g, take, 0, &tc);
        g.set(take, key::FADE_IN_CURVE, FadeCurve::EqualPower as i32);
        boxtime::set_fade_out(g, take, 0, &tc);
        g.set(take, key::FADE_OUT_CURVE, FadeCurve::EqualPower as i32);
        g.set(take, key::PHASE_INVERT, false);
        if !spec.source_file.is_empty() {
            g.set(take, key::SOURCE_FILE, spec.source_file.as_str());
        }
        g.set(take, key::MEDIA, spec.media.as_str());
        schema::append_child(g, comp_group, key::TAKES, take);
        self.graph.commit_transaction();
        take
    }

    pub fn set_active_take(&mut self, comp_group: Uuid, index: i32) {
        if self.graph.contains(comp_group) {
            self.graph.set(comp_group, key::ACTIVE_TAKE, index);
        }
    }

    pub fn active_take(&self, comp_group: Uuid) -> i32 {
        self.graph
            .get_box(comp_group)
            .map_or(0, |b| b.get(key::ACTIVE_TAKE).to_int())
    }

    /// The comps and the active index, as ONE undo step.
    pub(crate) fn write_comps(&mut self, comp_group: Uuid, comps: &[Comp], active: i32) {
        self.graph.begin_transaction();
        self.write_comps_raw(comp_group, comps, active);
        self.graph.commit_transaction();
    }

    /// The stored active index, clamped the way C++'s `jlimit (0, size - 1, ...)` clamps it.
    fn stored_active_clamped(&self, comp_group: Uuid, n: usize) -> usize {
        let a = self
            .graph
            .get_box(comp_group)
            .map_or(0, |b| b.get(key::ACTIVE_COMP).to_int());
        a.clamp(0, (n as i32 - 1).max(0)) as usize
    }

    pub fn set_comp_segments(&mut self, comp_group: Uuid, segments: &[CompSegment]) {
        if !self.graph.contains(comp_group) {
            return;
        }
        let mut comps = self.comps(comp_group);
        let ac = self.stored_active_clamped(comp_group, comps.len());
        comps[ac].segments = segments.to_vec();
        self.write_comps(comp_group, &comps, ac as i32);
    }

    pub fn comp_segments(&self, comp_group: Uuid) -> Vec<CompSegment> {
        let comps = self.comps(comp_group);
        if comps.is_empty() {
            return Vec::new();
        }
        comps[self.active_comp(comp_group) as usize]
            .segments
            .clone()
    }

    pub fn set_comp_xfade(&mut self, comp_group: Uuid, samples: i64) {
        if !self.graph.contains(comp_group) {
            return;
        }
        let mut comps = self.comps(comp_group);
        let ac = self.stored_active_clamped(comp_group, comps.len());
        comps[ac].xfade = samples.max(0);
        self.write_comps(comp_group, &comps, ac as i32);
    }

    pub fn comp_xfade(&self, comp_group: Uuid) -> i64 {
        let comps = self.comps(comp_group);
        if comps.is_empty() {
            0
        } else {
            comps[self.active_comp(comp_group) as usize].xfade
        }
    }

    /// Region-edge fades on the comp result, under the keys a clip uses; a hand-set fade is manual.
    pub fn set_comp_fade(&mut self, comp_group: Uuid, len: i64, curve: i32, fade_in: bool) {
        if !self.graph.contains(comp_group) {
            return;
        }
        let tc = self.time_conv();
        self.graph.begin_transaction();
        if fade_in {
            boxtime::set_fade_in(&mut self.graph, comp_group, len.max(0), &tc);
            self.graph.set(comp_group, key::FADE_IN_CURVE, curve);
            self.graph.set(comp_group, key::FADE_IN_XFADE, false);
        } else {
            boxtime::set_fade_out(&mut self.graph, comp_group, len.max(0), &tc);
            self.graph.set(comp_group, key::FADE_OUT_CURVE, curve);
            self.graph.set(comp_group, key::FADE_OUT_XFADE, false);
        }
        self.graph.commit_transaction();
    }

    fn set_on_comp(&mut self, comp_group: Uuid, key: &str, value: impl Into<zonus_box::Value>) {
        if self.graph.contains(comp_group) {
            let value = value.into();
            self.graph.transaction(|g| {
                g.set(comp_group, key, value);
            });
        }
    }

    /// The same key a clip's mute uses: a block in a lane that contributes audio or does not.
    pub fn set_comp_muted(&mut self, comp_group: Uuid, muted: bool) {
        self.set_on_comp(comp_group, key::MUTED, muted);
    }

    pub fn set_comp_gain(&mut self, comp_group: Uuid, gain: f32) {
        self.set_on_comp(comp_group, key::GAIN, f64::from(gain));
    }

    /// 0 (alpha 0) inherits the track colour, like a clip.
    pub fn set_comp_colour(&mut self, comp_group: Uuid, argb: u32) {
        self.set_on_comp(comp_group, key::COLOUR, argb as i32);
    }

    /// The result's name, on the comp-group box (independent of the A/B/C names); empty allowed.
    pub fn set_comp_result_name(&mut self, comp_group: Uuid, name: &str) {
        self.set_on_comp(comp_group, key::NAME, trimmed(name));
    }

    pub fn set_active_comp(&mut self, comp_group: Uuid, index: i32) {
        if self.graph.contains(comp_group) {
            let last = (self.comps(comp_group).len() as i32 - 1).max(0);
            self.graph
                .set(comp_group, key::ACTIVE_COMP, index.clamp(0, last));
        }
    }

    /// Comp `index`'s stored name (C++ `getCompName`); empty when it has none -- the UI then shows
    /// its letter -- or there is no such comp.
    pub fn comp_name(&self, comp_group: Uuid, index: i32) -> String {
        usize::try_from(index)
            .ok()
            .and_then(|i| self.comps(comp_group).into_iter().nth(i))
            .map(|c| c.name)
            .unwrap_or_default()
    }

    /// Renames one comp; empty means "back to its letter". The same name is not an edit.
    pub fn set_comp_name(&mut self, comp_group: Uuid, index: i32, name: &str) {
        if !self.graph.contains(comp_group) {
            return;
        }
        let mut comps = self.comps(comp_group);
        let Some(c) = usize::try_from(index).ok().and_then(|i| comps.get_mut(i)) else {
            return;
        };
        let t = trimmed(name);
        if c.name == t {
            return;
        }
        c.name = t;
        let active = self
            .graph
            .get_box(comp_group)
            .map_or(0, |b| b.get(key::ACTIVE_COMP).to_int());
        self.write_comps(comp_group, &comps, active);
    }

    /// Adds an empty comp, which becomes active. It inherits the crossfade of the comp it is added
    /// beside, so switching A to B does not change how the seams sound.
    pub fn add_comp(&mut self, comp_group: Uuid, name: &str) -> i32 {
        if !self.graph.contains(comp_group) {
            return 0;
        }
        let mut comps = self.comps(comp_group);
        let xfade = if comps.is_empty() {
            super::comp_xfade_samples(self.comp_xfade_ms(), self.sample_rate())
        } else {
            let at = self
                .active_comp(comp_group)
                .clamp(0, comps.len() as i32 - 1) as usize;
            comps[at].xfade
        };
        comps.push(Comp {
            name: name.into(),
            segments: Vec::new(),
            xfade,
        });
        let index = comps.len() as i32 - 1;
        self.write_comps(comp_group, &comps, index);
        index
    }

    /// Copies a comp (the active one for an index out of range), which becomes active.
    pub fn duplicate_comp(&mut self, comp_group: Uuid, index: i32, name: &str) -> i32 {
        if !self.graph.contains(comp_group) {
            return 0;
        }
        let mut comps = self.comps(comp_group);
        let src = if index >= 0 && (index as usize) < comps.len() {
            index as usize
        } else {
            self.active_comp(comp_group) as usize
        };
        let mut copy = comps[src].clone();
        copy.name = name.into();
        comps.push(copy);
        let index = comps.len() as i32 - 1;
        self.write_comps(comp_group, &comps, index);
        index
    }

    /// Removes a comp; the last one cannot go.
    pub fn remove_comp(&mut self, comp_group: Uuid, index: i32) {
        if !self.graph.contains(comp_group) {
            return;
        }
        let mut comps = self.comps(comp_group);
        if comps.len() <= 1 || index < 0 || index as usize >= comps.len() {
            return;
        }
        let mut active = self
            .graph
            .get_box(comp_group)
            .map_or(0, |b| b.get(key::ACTIVE_COMP).to_int());
        comps.remove(index as usize);
        if active > index {
            active -= 1;
        } else if active >= comps.len() as i32 {
            active = comps.len() as i32 - 1;
        }
        self.write_comps(comp_group, &comps, active);
    }

    /// Opening a take folder is looking, not an edit: view state.
    pub fn set_comp_expanded(&mut self, comp_group: Uuid, expanded: bool) {
        if self.graph.contains(comp_group) {
            self.graph
                .set_view_property(comp_group, key::COMP_EXPANDED, expanded);
        }
    }

    /// Undoable, unlike a track's height: resizing every fold at once is one step (0 = the default).
    pub fn set_comp_take_row_height(&mut self, comp_group: Uuid, px: i32) {
        if self.graph.contains(comp_group) {
            self.graph.set(comp_group, key::TAKE_ROW_H, px.max(0));
        }
    }

    pub fn set_all_comp_take_row_heights(&mut self, px: i32) {
        self.graph.begin_transaction();
        for t in self.tracks() {
            for cg in self.comp_group_ids(t) {
                if self.graph.contains(cg) {
                    self.graph.set(cg, key::TAKE_ROW_H, px.max(0));
                }
            }
        }
        self.graph.commit_transaction();
    }

    /// Removes comp groups with their takes, with no transaction of its own, and re-crossfades the
    /// tracks they were on.
    pub fn remove_comp_groups_in_transaction(&mut self, comp_groups: &[Uuid]) {
        let mut affected: Vec<Uuid> = Vec::new();
        for id in comp_groups {
            if let Some(i) = self.track_index_of_comp(*id) {
                let t = self.tracks()[i];
                if !affected.contains(&t) {
                    affected.push(t);
                }
                schema::remove_child(&mut self.graph, t, key::COMP_GROUPS, *id);
            }
            for take in self.take_ids(*id) {
                self.graph.delete_box(take);
            }
            self.graph.delete_box(*id);
        }
        for t in affected {
            self.crossfade_overlaps(t);
        }
    }

    pub fn remove_comp_groups(&mut self, comp_groups: &[Uuid]) {
        if comp_groups.is_empty() {
            return;
        }
        self.graph.begin_transaction();
        self.remove_comp_groups_in_transaction(comp_groups);
        self.graph.commit_transaction();
    }

    pub fn remove_all_comp_groups(&mut self, track: Uuid) {
        let ids = self.comp_group_ids(track);
        if !ids.is_empty() {
            self.remove_comp_groups(&ids);
        }
    }

    /// The fade curve a comp result reads when its box predates the keys.
    pub fn comp_fade_curve(&self, comp_group: Uuid, fade_in: bool) -> i32 {
        let k = if fade_in {
            key::FADE_IN_CURVE
        } else {
            key::FADE_OUT_CURVE
        };
        self.graph
            .get_box(comp_group)
            .and_then(|b| b.get_ref(k))
            .map_or(FadeCurve::EqualPower as i32, zonus_box::Value::to_int)
    }
}

/// A recording to place as a take ([`Project::add_recorded_take`]), in timeline samples.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct RecordedTakeSpec {
    pub name: String,
    /// Its audio's name in the project's media.
    pub media: String,
    pub source_file: String,
    pub lane: i32,
    /// Where it plays from on the timeline.
    pub start: i64,
    /// How far into the media it starts: the hidden head (pre-roll and latency) and any earlier
    /// loop passes.
    pub offset: i64,
    /// How long it plays.
    pub length: i64,
    /// The media's whole length.
    pub media_length: i64,
}
