//! Time-stretch, transpose and follow-tempo on clips: the graph side of `ProjectClipsStretch.cpp`,
//! `ProjectClipsTempo.cpp` and the settings of `ProjectClipsWarp.cpp`. Rendering a stretch (the
//! cache, the worker, the real-time player) is the engine's (P2).

use std::collections::BTreeMap;

use zonus_box::{BoxData, Uuid};

use super::Project;
use super::clip_internal::{
    MIN_WARP_GAP, WarpMarker, apply_stretch_ratio_to_box, beat_frame_of, box_formants,
    box_stretch_ratio, box_transpose, follow_tempo_beats, map_output_to_source, read_warp_markers,
    resolve_warp_collisions, same_markers, same_ratio, write_warp_markers,
};
use crate::boxtime;
use crate::schema::{self, key};
use crate::tempo_map::TempoMap;

impl Project {
    pub fn clip_stretch_ratio(&self, clip: Uuid) -> f64 {
        self.graph.get_box(clip).map_or(1.0, box_stretch_ratio)
    }

    /// Whether a clip's warp markers may be added or moved, and if not, why: not on a frozen track.
    /// A looped clip may (Rust only, the person's decision of 2026-10-27; C++ refused it as a
    /// stretch): a marker pins a source sample to an output position, and the loop repeats a fixed
    /// part of that output (`clip_loop`), so it means one thing there too.
    pub fn can_warp_clip(&self, clip: Uuid) -> Result<(), String> {
        if !self.graph.contains(clip) {
            return Err("there is no such clip".into());
        }
        if self.is_clip_edit_locked(clip) {
            return Err("the track is frozen - unfreeze it first".into());
        }
        Ok(())
    }

    /// Whether a clip may be stretched, and if not, why. A looped clip's window is a repeat count,
    /// not a length, so "stretch to this length" would have two meanings: refused.
    pub fn can_stretch_clip(&self, clip: Uuid) -> Result<(), String> {
        self.can_warp_clip(clip)?;
        let Some(b) = self.graph.get_box(clip) else {
            return Err("there is no such clip".into());
        };
        if b.get(key::LOOP_ENABLED).to_bool() {
            return Err(
                "a looped clip repeats to fill its window - turn the loop off first".into(),
            );
        }
        Ok(())
    }

    /// The ratio and the window together, one undo step. 1.0 is written rather than the key
    /// removed; a clip never stretched carries no key at all.
    pub fn set_clip_stretch_ratio(&mut self, clip: Uuid, ratio: f64) {
        if self.can_stretch_clip(clip).is_err() {
            return;
        }
        let tc = self.time_conv();
        self.graph.begin_transaction();
        apply_stretch_ratio_to_box(&mut self.graph, clip, &tc, ratio);
        self.graph.commit_transaction();
    }

    pub fn clip_transpose(&self, clip: Uuid) -> f64 {
        self.graph.get_box(clip).map_or(0.0, box_transpose)
    }

    /// Semitones, ±2 octaves: past that a phase vocoder is inventing rather than transposing.
    pub fn set_clip_transpose(&mut self, clip: Uuid, semitones: f64) {
        if self.can_stretch_clip(clip).is_err() {
            return;
        }
        let clamped = semitones.clamp(-24.0, 24.0);
        if same_ratio(clamped, self.clip_transpose(clip)) {
            return;
        }
        self.graph.set(clip, key::TRANSPOSE, clamped);
    }

    pub fn is_clip_preserving_formants(&self, clip: Uuid) -> bool {
        self.graph.get_box(clip).is_some_and(box_formants)
    }

    pub fn set_clip_preserve_formants(&mut self, clip: Uuid, preserve: bool) {
        if self.can_stretch_clip(clip).is_err() {
            return;
        }
        if self.is_clip_preserving_formants(clip) != preserve {
            self.graph.set(clip, key::PRESERVE_FORMANTS, preserve);
        }
    }

    /// "Make this that long", relative to what is on the timeline now and multiplied into the ratio
    /// already applied.
    pub fn stretch_clip_to_length(&mut self, clip: Uuid, target: i64) {
        let Some(b) = self.graph.get_box(clip) else {
            return;
        };
        if target <= 0 {
            return;
        }
        let current = boxtime::length(b, &self.time_conv());
        if current <= 0 {
            return;
        }
        let ratio = box_stretch_ratio(b) * (target as f64 / current as f64);
        self.set_clip_stretch_ratio(clip, ratio);
    }

    pub fn clip_native_tempo(&self, clip: Uuid) -> f64 {
        self.graph
            .get_box(clip)
            .and_then(|b| b.get_ref(key::CLIP_TEMPO))
            .map_or(0.0, |v| v.to_double().max(0.0))
    }

    /// The clip's own tempo, 20..400 BPM, or 0 for unknown.
    pub fn set_clip_native_tempo(&mut self, clip: Uuid, bpm: f64) {
        if self.graph.contains(clip) {
            self.graph.set(
                clip,
                key::CLIP_TEMPO,
                if bpm <= 0.0 {
                    0.0
                } else {
                    bpm.clamp(20.0, 400.0)
                },
            );
        }
    }

    /// Slower target, longer clip: the ratio is native over target. The native tempo is the one
    /// thing the audio cannot be asked after the fact, so without it this is refused.
    pub fn stretch_clip_to_tempo(&mut self, clip: Uuid, target_bpm: f64) -> Result<(), String> {
        self.can_stretch_clip(clip)?;
        let native = self.clip_native_tempo(clip);
        if native <= 0.0 {
            return Err("this clip's own tempo is not known - set Clip Tempo, or run Detect Tempo from Clip".into());
        }
        if target_bpm <= 0.0 {
            return Err("the target tempo has to be a real tempo".into());
        }
        self.set_clip_stretch_ratio(clip, native / target_bpm);
        Ok(())
    }

    /// Back to the clip as recorded: no following, ratio 1, no transpose, no formants, one step.
    pub fn reset_clip_time_and_pitch(&mut self, clip: Uuid) {
        if self.can_stretch_clip(clip).is_err() {
            return;
        }
        let tc = self.time_conv();
        self.graph.begin_transaction();
        self.graph.set(clip, key::FOLLOW_TEMPO, false);
        apply_stretch_ratio_to_box(&mut self.graph, clip, &tc, 1.0);
        self.graph.set(clip, key::TRANSPOSE, 0.0);
        self.graph.set(clip, key::PRESERVE_FORMANTS, false);
        self.graph.commit_transaction();
    }

    // --- follow tempo ------------------------------------------------------------------------

    pub fn is_clip_following_tempo(&self, clip: Uuid) -> bool {
        self.graph
            .get_box(clip)
            .is_some_and(|b| b.get(key::FOLLOW_TEMPO).to_bool())
    }

    /// A hand-placed marker's beat, on a following clip only (-1 elsewhere).
    pub(crate) fn manual_warp_beat(&self, b: &BoxData, output: i64) -> f64 {
        if !b.get(key::FOLLOW_TEMPO).to_bool() {
            return -1.0;
        }
        let frame = beat_frame_of(b, self.time_conv().rate());
        if frame.valid() {
            frame.beat_of(&self.tempo_map(), output)
        } else {
            -1.0
        }
    }

    /// Hand-placed markers with no beat yet get theirs read off where they sit now, against the map
    /// as it was before the change being applied.
    pub(crate) fn capture_manual_warp_beats(&mut self, clip: Uuid, old_map: &TempoMap) -> bool {
        let tc = self.time_conv();
        let Some(b) = self.graph.get_box(clip) else {
            return false;
        };
        let frame = beat_frame_of(b, tc.rate());
        if !frame.valid() {
            return false;
        }
        let mut markers = read_warp_markers(b, &tc);
        let mut changed = false;
        for m in markers.iter_mut().filter(|m| !m.automatic && m.beat < 0.0) {
            m.beat = frame.beat_of(old_map, m.dst);
            changed = true;
        }
        if changed {
            self.graph
                .set(clip, key::WARP_MARKERS, write_warp_markers(&tc, &markers));
        }
        changed
    }

    /// WHICH source sample plays at each beat RIGHT NOW, before the ratio moves: what makes the
    /// clip bend rather than scale.
    pub(crate) fn capture_follow_tempo_anchors(
        &self,
        b: &BoxData,
        old_map: &TempoMap,
        new_map: &TempoMap,
    ) -> BTreeMap<u64, (f64, i64)> {
        let mut out = BTreeMap::new();
        let tc = self.time_conv();
        let sr = tc.rate();
        let beats = b
            .get_ref(key::FOLLOW_BEATS)
            .map_or(0.0, zonus_box::Value::to_double);
        let ratio = box_stretch_ratio(b);
        if sr <= 0.0 || beats <= 0.0 || ratio <= 0.0 {
            return out;
        }
        let frame = beat_frame_of(b, sr);
        let start_beat = old_map.time_to_beat(frame.start_sec);
        let (offset_out, length_out) = (boxtime::offset(b, &tc), boxtime::length(b, &tc));
        let offset_orig = (offset_out as f64 / ratio).round() as i64;
        let length_orig = (length_out as f64 / ratio).round() as i64;
        let markers = read_warp_markers(b, &tc);
        for beat in follow_tempo_beats(new_map, start_beat, beats) {
            if markers
                .iter()
                .any(|m| m.automatic && (m.beat - beat).abs() < 1.0e-9)
            {
                continue; // it already has one; that marker's own source point is what it keeps
            }
            let src = map_output_to_source(
                &markers,
                frame.dst_of(old_map, beat),
                ratio,
                offset_orig + length_orig,
            );
            out.insert(beat.to_bits(), (beat, src));
        }
        out
    }

    /// Replaces the generated markers: the window's edges, then one per beat that matters, each
    /// keeping the source it was first given (or the anchor captured before the ratio moved) and
    /// landing where the map now puts its beat. Hand-placed markers keep their source and follow
    /// their beat. True when anything changed.
    pub(crate) fn rebuild_follow_tempo_warp(
        &mut self,
        clip: Uuid,
        map: &TempoMap,
        anchors: &BTreeMap<u64, (f64, i64)>,
    ) -> bool {
        let tc = self.time_conv();
        let sr = tc.rate();
        let Some(b) = self.graph.get_box(clip) else {
            return false;
        };
        let beats = b
            .get_ref(key::FOLLOW_BEATS)
            .map_or(0.0, zonus_box::Value::to_double);
        let ratio = box_stretch_ratio(b);
        if sr <= 0.0 || beats <= 0.0 || ratio <= 0.0 {
            return false;
        }
        let (offset_out, length_out) = (boxtime::offset(b, &tc), boxtime::length(b, &tc));
        let frame = beat_frame_of(b, sr);
        let start_beat = map.time_to_beat(frame.start_sec);
        let offset_orig = (offset_out as f64 / ratio).round() as i64;
        let length_orig = (length_out as f64 / ratio).round() as i64;
        if length_orig <= 0 {
            return false;
        }
        let markers = read_warp_markers(b, &tc);
        let mut kept: Vec<WarpMarker> = markers.iter().filter(|m| !m.automatic).copied().collect();
        for m in kept.iter_mut().filter(|m| m.beat >= 0.0) {
            // The low bound wins where the two cross.
            let (lo, hi, v) = (
                offset_out,
                offset_out + length_out,
                frame.dst_of(map, m.beat),
            );
            m.dst = if v < lo {
                lo
            } else if hi < v {
                hi
            } else {
                v
            };
        }
        kept.push(WarpMarker {
            src: offset_orig,
            dst: offset_out,
            automatic: true,
            beat: start_beat,
        });
        kept.push(WarpMarker {
            src: offset_orig + length_orig,
            dst: offset_out + length_out,
            automatic: true,
            beat: start_beat + beats,
        });
        for beat in follow_tempo_beats(map, start_beat, beats) {
            let dst = frame.dst_of(map, beat);
            let mut src = markers
                .iter()
                .find(|m| m.automatic && (m.beat - beat).abs() < 1.0e-9)
                .map_or(-1, |m| m.src);
            if src < 0
                && let Some((_, s)) = anchors.get(&beat.to_bits())
            {
                src = *s;
            }
            if src < 0 || src < offset_orig || src > offset_orig + length_orig {
                continue;
            }
            if kept
                .iter()
                .any(|m| (m.src - src).abs() < MIN_WARP_GAP || (m.dst - dst).abs() < MIN_WARP_GAP)
            {
                continue;
            }
            kept.push(WarpMarker {
                src,
                dst,
                automatic: true,
                beat,
            });
        }
        let out = resolve_warp_collisions(kept);
        if same_markers(&out, &markers) {
            return false;
        }
        self.graph
            .set(clip, key::WARP_MARKERS, write_warp_markers(&tc, &out));
        true
    }

    /// Follow-tempo on or off, one undo step. Off keeps the length it plays at, drops the generated
    /// markers, and makes the hand-placed ones forget their beat. On captures the span the clip has
    /// now, which makes switching it on silent.
    pub fn set_clip_follow_tempo(&mut self, clip: Uuid, follow: bool) -> Result<(), String> {
        let Some(b) = self.graph.get_box(clip) else {
            return Err("there is no such clip".into());
        };
        let tc = self.time_conv();
        if !follow {
            let before = read_warp_markers(b, &tc);
            let kept: Vec<WarpMarker> = before
                .iter()
                .filter(|m| !m.automatic)
                .map(|m| WarpMarker { beat: -1.0, ..*m })
                .collect();
            self.graph.begin_transaction();
            self.graph.set(clip, key::FOLLOW_TEMPO, false);
            if !same_markers(&kept, &before) {
                self.graph
                    .set(clip, key::WARP_MARKERS, write_warp_markers(&tc, &kept));
            }
            self.graph.commit_transaction();
            return Ok(());
        }
        self.can_stretch_clip(clip)?;
        let map = self.tempo_map();
        let beats = self.clip_span_in_beats(b, &map);
        if beats <= 0.0 {
            return Err("this clip covers no time on the grid".into());
        }
        self.graph.begin_transaction();
        self.graph.set(clip, key::FOLLOW_TEMPO, true);
        self.graph.set(clip, key::FOLLOW_BEATS, beats);
        self.capture_manual_warp_beats(clip, &map);
        let wanted = self
            .graph
            .get_box(clip)
            .map_or(0.0, |b| self.follow_tempo_ratio_for(b, &map));
        if wanted > 0.0 {
            apply_stretch_ratio_to_box(&mut self.graph, clip, &tc, wanted);
        }
        let anchors = self
            .graph
            .get_box(clip)
            .map(|b| self.capture_follow_tempo_anchors(b, &map, &map))
            .unwrap_or_default();
        self.rebuild_follow_tempo_warp(clip, &map, &anchors);
        self.graph.commit_transaction();
        Ok(())
    }

    /// Every following clip re-stretched and re-warped for a tempo change from `before` to `map`,
    /// inside the tempo edit's transaction. ORDER is the whole thing: capture where each new marker's
    /// audio is now (old map, old ratio), then move the ratio, then place the markers on the new map.
    pub(crate) fn update_follow_tempo_clips(&mut self, before: &TempoMap, map: &TempoMap) -> bool {
        let tc = self.time_conv();
        let mut any = false;
        for t in self.tracks() {
            let clips = self
                .graph
                .get_box(t)
                .map(|tb| schema::child_ids(tb, key::CLIPS))
                .unwrap_or_default();
            for c in clips {
                if !self
                    .graph
                    .get_box(c)
                    .is_some_and(|b| b.get(key::FOLLOW_TEMPO).to_bool())
                {
                    continue;
                }
                if self.can_stretch_clip(c).is_err() {
                    continue; // frozen or looped: it keeps following once the reason goes away
                }
                if self
                    .graph
                    .get_box(c)
                    .is_some_and(|b| !b.has(key::FOLLOW_BEATS))
                {
                    let captured = self
                        .graph
                        .get_box(c)
                        .map_or(0.0, |b| self.clip_span_in_beats(b, before));
                    if captured > 0.0 {
                        self.graph.set(c, key::FOLLOW_BEATS, captured);
                    }
                }
                self.capture_manual_warp_beats(c, before);
                let anchors = self
                    .graph
                    .get_box(c)
                    .map(|b| self.capture_follow_tempo_anchors(b, before, map))
                    .unwrap_or_default();
                let wanted = self
                    .graph
                    .get_box(c)
                    .map_or(0.0, |b| self.follow_tempo_ratio_for(b, map));
                if wanted > 0.0 {
                    any = apply_stretch_ratio_to_box(&mut self.graph, c, &tc, wanted) || any;
                }
                any = self.rebuild_follow_tempo_warp(c, map, &anchors) || any;
            }
        }
        any
    }

    /// Every stored beat moved by `shift` for a grid-offset change: marker beats (one pushed below
    /// zero becomes "none"), comp and take start beats. Frozen and looped clips shift too.
    pub(crate) fn shift_follow_tempo_beats(&mut self, shift: f64) {
        if shift.abs() < 1.0e-12 {
            return;
        }
        let tc = self.time_conv();
        let shift_markers = |p: &mut Project, b: Uuid| {
            let Some(bx) = p.graph.get_box(b) else {
                return;
            };
            let mut warp = read_warp_markers(bx, &tc);
            let mut changed = false;
            for m in warp.iter_mut().filter(|m| m.beat >= 0.0) {
                m.beat = if m.beat + shift >= 0.0 {
                    m.beat + shift
                } else {
                    -1.0
                };
                changed = true;
            }
            if changed {
                p.graph
                    .set(b, key::WARP_MARKERS, write_warp_markers(&tc, &warp));
            }
        };
        let shift_start = |p: &mut Project, b: Uuid| {
            if let Some(v) = p
                .graph
                .get_box(b)
                .and_then(|bx| bx.get_ref(key::FOLLOW_START_BEAT))
                .map(zonus_box::Value::to_double)
            {
                p.graph.set(b, key::FOLLOW_START_BEAT, v + shift);
            }
        };
        for t in self.tracks() {
            let Some(tb) = self.graph.get_box(t) else {
                continue;
            };
            let (clips, groups) = (
                schema::child_ids(tb, key::CLIPS),
                schema::child_ids(tb, key::COMP_GROUPS),
            );
            for c in clips {
                if self.graph.contains(c) {
                    shift_markers(self, c);
                }
            }
            for g in groups {
                if !self.graph.contains(g) {
                    continue;
                }
                shift_start(self, g);
                for k in self.take_ids(g) {
                    if self.graph.contains(k) {
                        shift_start(self, k);
                        shift_markers(self, k);
                    }
                }
            }
        }
    }

    // --- project-wide stretch settings (view state: facts about this machine, not the music) -----

    fn root_flag(&self, k: &str, absent: bool) -> bool {
        match self.root_box().and_then(|r| r.get_ref(k)) {
            Some(v) => v.to_bool(),
            None => absent,
        }
    }

    pub fn is_draft_stretch_while_editing(&self) -> bool {
        self.root_box()
            .is_some_and(|r| r.get(key::DRAFT_STRETCH_WHILE_EDITING).to_bool())
    }

    pub fn set_draft_stretch_while_editing(&mut self, on: bool) {
        if self.root_box().is_some() && self.is_draft_stretch_while_editing() != on {
            self.set_view_property(key::DRAFT_STRETCH_WHILE_EDITING, on);
        }
    }

    /// Absent is on: it is what stops opening a project re-rendering everything.
    pub fn is_caching_stretch_renders(&self) -> bool {
        self.root_box().is_none() || self.root_flag(key::CACHE_STRETCH_RENDERS, true)
    }

    pub fn set_caching_stretch_renders(&mut self, on: bool) {
        if self.root_box().is_some() && self.is_caching_stretch_renders() != on {
            self.set_view_property(key::CACHE_STRETCH_RENDERS, on);
        }
    }

    pub fn is_realtime_stretch_finer(&self) -> bool {
        self.root_box()
            .is_some_and(|r| r.get(key::REALTIME_STRETCH_FINER).to_bool())
    }

    pub fn set_realtime_stretch_finer(&mut self, on: bool) {
        if self.root_box().is_some() && self.is_realtime_stretch_finer() != on {
            self.set_view_property(key::REALTIME_STRETCH_FINER, on);
        }
    }

    /// Absent is on: a bend can be streamed now, so re-rendering is the slow answer.
    pub fn is_follow_tempo_realtime(&self) -> bool {
        self.root_box().is_some() && self.root_flag(key::FOLLOW_TEMPO_REALTIME, true)
    }

    pub fn set_follow_tempo_realtime(&mut self, on: bool) {
        if self.root_box().is_some() && self.is_follow_tempo_realtime() != on {
            self.set_view_property(key::FOLLOW_TEMPO_REALTIME, on);
        }
    }
}
