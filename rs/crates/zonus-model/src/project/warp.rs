//! Warp markers on a clip: the editing half of `ProjectClipsWarp.cpp`.
//!
//! A marker pins a SOURCE sample to an OUTPUT sample. Placing one never moves audio (it is pinned
//! where it already lands); dragging one bends the span between its hand-placed neighbours; the
//! generated markers belong to the tempo and are neither dragged nor deleted. The maps need the
//! media's length, which the runtime reports (`note_media_length`); a clip with none reported takes
//! no new marker, as a C++ clip with no runtime side takes none.

use zonus_box::{BoxData, Uuid};

use super::Project;
use super::clip_internal::{
    MIN_WARP_GAP, WarpMarker, box_stretch_ratio, free_span_around, map_output_to_source,
    map_through_warp, markers_bend, read_warp_markers, resolve_warp_collisions, warp_end_slopes,
    write_warp_markers,
};
use crate::boxtime;
use crate::schema::key;
use crate::warp_schedule::{Point, WarpSchedule};

impl Project {
    pub fn warp_markers(&self, clip: Uuid) -> Vec<WarpMarker> {
        let tc = self.time_conv();
        self.graph
            .get_box(clip)
            .map(|b| read_warp_markers(b, &tc))
            .unwrap_or_default()
    }

    /// Whether the markers bend the clip rather than restate its plain ratio.
    pub fn is_clip_warped(&self, clip: Uuid) -> bool {
        self.graph
            .get_box(clip)
            .is_some_and(|b| markers_bend(&self.warp_markers(clip), box_stretch_ratio(b)))
    }

    pub fn warp_source_to_output(&self, clip: Uuid, source: i64) -> i64 {
        let Some(b) = self.graph.get_box(clip) else {
            return source;
        };
        map_through_warp(
            &self.warp_markers(clip),
            source,
            box_stretch_ratio(b),
            self.media_length_of(clip),
        )
    }

    /// The map with `markers` (a drag in progress, say) read backwards.
    pub fn warp_output_to_source(&self, clip: Uuid, markers: &[WarpMarker], output: i64) -> i64 {
        let Some(b) = self.graph.get_box(clip) else {
            return output;
        };
        map_output_to_source(
            markers,
            output,
            box_stretch_ratio(b),
            self.media_length_of(clip),
        )
    }

    /// The rate of one segment: -1 the head, `len - 1` the tail, both the stretcher's own ends.
    pub fn warp_segment_rate(&self, clip: Uuid, markers: &[WarpMarker], segment: i32) -> f64 {
        let Some(b) = self.graph.get_box(clip) else {
            return 1.0;
        };
        let ratio = box_stretch_ratio(b);
        if markers.is_empty() {
            return ratio;
        }
        let ends = warp_end_slopes(markers, ratio.max(1.0e-6), self.media_length_of(clip));
        if segment < 0 {
            return ends.head;
        }
        if segment as usize >= markers.len() - 1 {
            return ends.tail;
        }
        let (a, b) = (markers[segment as usize], markers[segment as usize + 1]);
        let ds = (b.src - a.src) as f64;
        if ds > 0.0 {
            (b.dst - a.dst) as f64 / ds
        } else {
            ratio
        }
    }

    /// -1 nothing in the way, -2 refused (someone's own marker, or the window's edge), otherwise the
    /// generated marker the new one would land on, to be handed over.
    fn warp_add_collision(markers: &[WarpMarker], src: i64, dst: i64) -> i32 {
        let mut adoptable = -1;
        for (i, m) in markers.iter().enumerate() {
            let hit = (m.src - src).abs() < MIN_WARP_GAP
                || (dst >= 0 && (m.dst - dst).abs() < MIN_WARP_GAP);
            if !hit {
                continue;
            }
            if !m.automatic || i == 0 || i + 1 == markers.len() {
                return -2;
            }
            if adoptable < 0 {
                adoptable = i as i32;
            }
        }
        adoptable
    }

    /// Placing a marker where the tempo already put one HANDS IT OVER: same src and dst, so nothing
    /// moves; what changes is who owns the beat.
    fn adopt_generated_warp_marker(
        &mut self,
        clip: Uuid,
        mut markers: Vec<WarpMarker>,
        index: i32,
    ) -> i32 {
        let beat = self.graph.get_box(clip).map_or(-1.0, |b| {
            self.manual_warp_beat(b, markers[index as usize].dst)
        });
        markers[index as usize].automatic = false;
        markers[index as usize].beat = beat;
        let tc = self.time_conv();
        self.graph
            .set(clip, key::WARP_MARKERS, write_warp_markers(&tc, &markers));
        index
    }

    fn insert_marker(
        &mut self,
        clip: Uuid,
        mut markers: Vec<WarpMarker>,
        added: WarpMarker,
    ) -> i32 {
        markers.push(added);
        markers.sort_by_key(|m| m.src);
        let tc = self.time_conv();
        self.graph
            .set(clip, key::WARP_MARKERS, write_warp_markers(&tc, &markers));
        markers
            .iter()
            .position(|m| m.src == added.src)
            .map_or(-1, |i| i as i32)
    }

    /// A marker at a source sample, pinned where that sample lands now. Its index, or -1.
    pub fn add_warp_marker(&mut self, clip: Uuid, source: i64) -> i32 {
        if self.can_warp_clip(clip).is_err() || source < 0 {
            return -1;
        }
        let media = self.media_length_of(clip);
        let Some(b) = self.graph.get_box(clip) else {
            return -1;
        };
        if media <= 0 || source >= media {
            return -1;
        }
        let markers = self.warp_markers(clip);
        match Self::warp_add_collision(&markers, source, -1) {
            -1 => {}
            -2 => return -1,
            hit => return self.adopt_generated_warp_marker(clip, markers, hit),
        }
        let dst = map_through_warp(&markers, source, box_stretch_ratio(b), media);
        // {src, dst} and nothing else: hand-placed, no beat (-1), as C++'s two-member initialiser.
        self.insert_marker(
            clip,
            markers,
            WarpMarker {
                src: source,
                dst,
                ..WarpMarker::default()
            },
        )
    }

    /// A marker at an OUTPUT position: what plays there, pinned there. Its index, or -1.
    pub fn add_warp_marker_at_output(&mut self, clip: Uuid, output: i64) -> i32 {
        if self.can_warp_clip(clip).is_err() || output < 0 {
            return -1;
        }
        let media = self.media_length_of(clip);
        let Some(b) = self.graph.get_box(clip) else {
            return -1;
        };
        if media <= 0 {
            return -1;
        }
        let markers = self.warp_markers(clip);
        let src = map_output_to_source(&markers, output, box_stretch_ratio(b), media);
        if src < 0 || src >= media {
            return -1;
        }
        match Self::warp_add_collision(&markers, src, output) {
            -1 => {}
            -2 => return -1,
            hit => return self.adopt_generated_warp_marker(clip, markers, hit),
        }
        let beat = self.manual_warp_beat(b, output);
        self.insert_marker(
            clip,
            markers,
            WarpMarker {
                src,
                dst: output,
                automatic: false,
                beat,
            },
        )
    }

    /// Between the HAND-PLACED neighbours (generated markers give way), and inside the window.
    fn clamp_warp_drag(&self, b: &BoxData, markers: &[WarpMarker], index: usize, dst: i64) -> i64 {
        let mut lo = 0i64;
        let mut hi = i64::MAX / 4;
        if let Some(m) = markers[..index].iter().rev().find(|m| !m.automatic) {
            lo = m.dst + MIN_WARP_GAP;
        }
        if let Some(m) = markers[index + 1..].iter().find(|m| !m.automatic) {
            hi = m.dst - MIN_WARP_GAP;
        }
        let tc = self.time_conv();
        let (offset_out, length_out) = (boxtime::offset(b, &tc), boxtime::length(b, &tc));
        if length_out > MIN_WARP_GAP * 2 {
            lo = lo.max(offset_out + MIN_WARP_GAP);
            hi = hi.min(offset_out + length_out - MIN_WARP_GAP);
        }
        let hi = lo.max(hi);
        if dst < lo {
            lo
        } else if hi < dst {
            hi
        } else {
            dst
        }
    }

    /// What a drag WILL leave behind, for a preview that loses the markers the release will lose.
    pub fn warp_markers_after_move(&self, clip: Uuid, index: i32, dst: i64) -> Vec<WarpMarker> {
        let Some(b) = self.graph.get_box(clip) else {
            return Vec::new();
        };
        let mut markers = self.warp_markers(clip);
        if index < 0 || index as usize >= markers.len() || markers[index as usize].automatic {
            return markers;
        }
        let i = index as usize;
        markers[i].dst = self.clamp_warp_drag(b, &markers, i, dst);
        markers[i].beat = self.manual_warp_beat(b, markers[i].dst);
        resolve_warp_collisions(free_span_around(markers, index))
    }

    /// Drags a hand-placed marker, and the follow-tempo rebuild it forces, as one undo step. Where it
    /// landed, or -1.
    pub fn move_warp_marker(&mut self, clip: Uuid, index: i32, dst: i64) -> i64 {
        if self.can_warp_clip(clip).is_err() {
            return -1;
        }
        let Some(b) = self.graph.get_box(clip) else {
            return -1;
        };
        let mut markers = self.warp_markers(clip);
        if index < 0 || index as usize >= markers.len() || markers[index as usize].automatic {
            return -1;
        }
        let i = index as usize;
        let landed = self.clamp_warp_drag(b, &markers, i, dst);
        if landed == markers[i].dst {
            return landed;
        }
        markers[i].dst = landed;
        markers[i].beat = self.manual_warp_beat(b, landed);
        let follows = b.get(key::FOLLOW_TEMPO).to_bool();
        let tc = self.time_conv();
        self.graph.begin_transaction();
        // Written AS DRAGGED, out of order and all: the rebuild resolves that, and it can keep a
        // generated marker's source only while the marker is there to be recognised by its beat.
        self.graph.set(
            clip,
            key::WARP_MARKERS,
            write_warp_markers(&tc, &free_span_around(markers, index)),
        );
        if follows {
            self.rebuild_after_warp_edit(clip);
        }
        self.graph.commit_transaction();
        landed
    }

    fn rebuild_after_warp_edit(&mut self, clip: Uuid) {
        let map = self.tempo_map();
        let anchors = self
            .graph
            .get_box(clip)
            .map(|b| self.capture_follow_tempo_anchors(b, &map, &map))
            .unwrap_or_default();
        self.rebuild_follow_tempo_warp(clip, &map, &anchors);
    }

    /// The nearest hand-placed marker within `tolerance` of an output position, or -1.
    pub fn hand_placed_warp_marker_near(&self, clip: Uuid, output: i64, tolerance: i64) -> i32 {
        let mut best = -1;
        let mut best_dist = tolerance + 1;
        for (i, m) in self
            .warp_markers(clip)
            .iter()
            .enumerate()
            .filter(|(_, m)| !m.automatic)
        {
            let d = (m.dst - output).abs();
            if d < best_dist {
                best_dist = d;
                best = i as i32;
            }
        }
        best
    }

    pub fn remove_warp_marker_near(&mut self, clip: Uuid, output: i64, tolerance: i64) -> i32 {
        let i = self.hand_placed_warp_marker_near(clip, output, tolerance);
        if i >= 0 {
            self.remove_warp_marker(clip, i);
        }
        i
    }

    /// Deletes a hand-placed marker, with the rebuild it forces, as one undo step. One that bent
    /// the span frees the span as a drag does, or the bend would outlive the marker.
    pub fn remove_warp_marker(&mut self, clip: Uuid, index: i32) {
        let Some(b) = self.graph.get_box(clip) else {
            return;
        };
        let mut markers = self.warp_markers(clip);
        if index < 0 || index as usize >= markers.len() || markers[index as usize].automatic {
            return;
        }
        let gone = markers[index as usize];
        let mut without = markers.clone();
        without.remove(index as usize);
        let bent = (map_through_warp(
            &without,
            gone.src,
            box_stretch_ratio(b),
            self.media_length_of(clip),
        ) - gone.dst)
            .abs()
            > 8;
        if bent {
            markers = free_span_around(markers, index);
            markers.retain(|m| {
                !(m.src == gone.src
                    && m.dst == gone.dst
                    && m.automatic == gone.automatic
                    && (m.beat - gone.beat).abs() <= 1.0e-9)
            });
        } else {
            markers = without;
        }
        let follows = b.get(key::FOLLOW_TEMPO).to_bool();
        let tc = self.time_conv();
        self.graph.begin_transaction();
        self.graph
            .set(clip, key::WARP_MARKERS, write_warp_markers(&tc, &markers));
        if follows {
            self.rebuild_after_warp_edit(clip);
        }
        self.graph.commit_transaction();
    }

    pub fn hand_placed_warp_marker_count(&self, clip: Uuid) -> usize {
        self.warp_markers(clip)
            .iter()
            .filter(|m| !m.automatic)
            .count()
    }

    /// Drops the hand-placed markers only: the generated ones are where tempo points fall.
    pub fn clear_warp_markers(&mut self, clip: Uuid) {
        if !self
            .graph
            .get_box(clip)
            .is_some_and(|b| b.has(key::WARP_MARKERS))
        {
            return;
        }
        let markers = self.warp_markers(clip);
        if markers.iter().all(|m| m.automatic) {
            return;
        }
        let kept: Vec<WarpMarker> = markers.into_iter().filter(|m| m.automatic).collect();
        let tc = self.time_conv();
        self.graph
            .set(clip, key::WARP_MARKERS, write_warp_markers(&tc, &kept));
    }

    /// The warp as the streaming player plays it (`warpScheduleFor`): uniform at the clip's ratio
    /// unless the markers bend it, the ends from `warp_end_slopes`, and no point past the end
    /// of the media (a rounded edge marker can land a sample beyond it, and a point there makes the
    /// tail run backwards and clamps the clip short).
    pub fn warp_schedule_for(&self, clip: Uuid) -> WarpSchedule {
        self.warp_schedule_with_length(clip, self.media_length_of(clip))
    }

    /// `warp_schedule_for` against a media length the caller gives; 0 means unknown, and then no
    /// marker is dropped and both ends run at the clip's ratio. The runtime builder passes the
    /// length of the media it opened, so the end slopes anchor the tail.
    pub fn warp_schedule_with_length(&self, clip: Uuid, media_len: i64) -> WarpSchedule {
        let Some(b) = self.graph.get_box(clip) else {
            return WarpSchedule::default();
        };
        let ratio = box_stretch_ratio(b).max(1.0e-6);
        let mut sch = WarpSchedule::uniform(ratio);
        let markers = self.warp_markers(clip);
        if !markers_bend(&markers, ratio) {
            return sch;
        }
        let ends = warp_end_slopes(&markers, ratio, media_len);
        (sch.head_rate, sch.tail_rate) = (ends.head, ends.tail);
        // A marker PAST the media's end (an edge marker rounded a sample beyond it) is no point on
        // this map; one AT the end is the end itself -- a follow-tempo clip's generated end marker
        // -- and dropping it ran the tail on at the box ratio. (C++ dropped both; fixed in both.)
        sch.points = markers
            .iter()
            .filter(|m| !(media_len > 0 && m.src > media_len))
            .map(|m| Point {
                src: m.src,
                dst: m.dst,
            })
            .collect();
        let sane = |r: f64| r > 0.0 && r.is_finite();
        if !sane(sch.tail_rate) {
            sch.tail_rate = ratio;
        }
        if !sane(sch.head_rate) {
            sch.head_rate = ratio;
        }
        if sch.points.is_empty() {
            (sch.head_rate, sch.tail_rate) = (ratio, ratio);
        }
        sch
    }
}
