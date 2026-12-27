//! The meter map as edited (the meter half of `ProjectTempo.cpp`) and the edits that snap to its
//! grid: tempo points (`snapTempoPointsToGrid`) and clip and comp starts (`quantizeStarts` of
//! `ProjectClips.cpp`), plus the beats the tempo analysers start from.

use zonus_box::Uuid;

use super::Project;
use crate::boxtime;
use crate::meter_map::MeterMap;
use crate::schema::{self, key};
use crate::timeline::{MeterPoint, TimeSignature};

impl Project {
    /// The project's meter map as of the last committed change (see `tempo_cache`).
    pub fn meter_map(&self) -> MeterMap {
        let now = self.graph.sync_count();
        if let Some((at, map)) = self.meter_cache.borrow().as_ref()
            && *at == now
        {
            return map.clone();
        }
        let map = MeterMap::new(self.read_meter_points());
        *self.meter_cache.borrow_mut() = Some((now, map.clone()));
        map
    }

    /// The meter points on the root as they are stored; a project from before the meter map has
    /// none, which reads as one 4/4.
    fn read_meter_points(&self) -> Vec<MeterPoint> {
        let Some(root) = self.root_box() else {
            return vec![MeterPoint::default()];
        };
        let int = |v: &zonus_box::Value, k: &str, d: i32| {
            v.as_object()
                .and_then(|o| o.get(k))
                .map_or(d, |x| x.to_int())
        };
        let mut out: Vec<MeterPoint> = root
            .get(key::METER_POINTS)
            .as_array()
            .unwrap_or(&[])
            .iter()
            .map(|v| MeterPoint {
                bar: int(v, "bar", 0),
                sig: TimeSignature {
                    numerator: int(v, "num", 4),
                    denominator: int(v, "den", 4),
                },
            })
            .collect();
        if out.is_empty() {
            out.push(MeterPoint::default());
        }
        out
    }

    /// The starting meter.
    pub fn time_signature(&self) -> TimeSignature {
        self.meter_map().points()[0].sig
    }

    /// Replaces the meter points (sorted, normalised, a bar-0 point ensured), one undo step.
    pub fn set_meter_points(&mut self, points: Vec<MeterPoint>) {
        if self.root_box().is_none() {
            return;
        }
        let canonical = MeterMap::new(points);
        let root = self.root;
        self.graph.begin_transaction();
        self.graph.set(
            root,
            key::METER_POINTS,
            schema::meter_points_to_value(canonical.points()),
        );
        self.graph.commit_transaction();
    }

    /// The starting meter; later changes keep theirs.
    pub fn set_time_signature(&mut self, sig: TimeSignature) {
        let mut points = self.meter_map().points().to_vec();
        points[0].sig = sig;
        self.set_meter_points(points);
    }

    /// A meter change at `bar`, replacing one already there.
    pub fn add_meter_point(&mut self, bar: i32, sig: TimeSignature) {
        let mut points = self.meter_map().points().to_vec();
        match points.iter_mut().find(|p| p.bar == bar) {
            Some(p) => p.sig = sig,
            None => points.push(MeterPoint { bar, sig }),
        }
        self.set_meter_points(points);
    }

    /// Removes a point; the last one stays (a removed bar-0 point comes back as 4/4 when others
    /// remain, as in C++).
    pub fn remove_meter_point(&mut self, index: i32) {
        let mut points = self.meter_map().points().to_vec();
        if index < 0 || index as usize >= points.len() || points.len() <= 1 {
            return;
        }
        points.remove(index as usize);
        self.set_meter_points(points);
    }

    pub fn set_meter_point(&mut self, index: i32, bar: i32, sig: TimeSignature) {
        let mut points = self.meter_map().points().to_vec();
        let Some(p) = usize::try_from(index).ok().and_then(|i| points.get_mut(i)) else {
            return;
        };
        *p = MeterPoint { bar, sig };
        self.set_meter_points(points);
    }

    // --- grid snapping ---------------------------------------------------------------------------

    /// Snaps tempo points to the felt-beat grid; point 0 is a fixed anchor. Nothing moves → no step.
    pub fn snap_tempo_points_to_grid(&mut self, indices: &[i32]) {
        let tempo = self.tempo_map();
        let meter = self.meter_map();
        let mut points = tempo.points().to_vec();
        let offset = tempo.beat_offset();
        let mut changed = false;
        for &i in indices {
            if i <= 0 || i as usize >= points.len() {
                continue;
            }
            let p = &mut points[i as usize];
            let snapped = meter.nearest_grid_beat(p.beat + offset) - offset;
            if !approximately_equal(snapped, p.beat) {
                p.beat = snapped;
                changed = true;
            }
        }
        if changed {
            self.set_tempo_points(points);
        }
    }

    /// Snaps the starts of clips (locked ones skipped) and comp results to a grid of `step` beats
    /// (0 or less: bar lines), one undo step; clips re-crossfade, comps move with their segments.
    pub fn quantize_starts(&mut self, clips: &[Uuid], comp_groups: &[Uuid], step: f64) {
        let clips = self.unlocked_clips(clips);
        if clips.is_empty() && comp_groups.is_empty() {
            return;
        }
        let tc = self.time_conv();
        let sr = tc.rate();
        if sr <= 0.0 {
            return;
        }
        let (tempo, meter) = (self.tempo_map(), self.meter_map());
        let snapped = |cur: i64| {
            let beat = tempo.time_to_beat(cur as f64 / sr);
            ((tempo.beat_to_time(meter.nearest_grid_beat_step(beat, step)) * sr).round() as i64)
                .max(0)
        };

        self.graph.begin_transaction();
        let mut affected: Vec<Uuid> = Vec::new();
        for id in clips {
            let Some(b) = self.graph.get_box(id) else {
                continue;
            };
            let cur = boxtime::start(b, &tc);
            let ns = snapped(cur);
            if ns != cur {
                boxtime::set_start(&mut self.graph, id, ns, &tc);
                if let Some(t) = self.track_of_clip(id)
                    && !affected.contains(&t)
                {
                    affected.push(t);
                }
            }
        }
        for t in affected {
            self.crossfade_overlaps(t);
        }
        for &cg in comp_groups {
            let Some(b) = self.graph.get_box(cg) else {
                continue;
            };
            let cur = boxtime::start(b, &tc);
            let ns = snapped(cur);
            if ns != cur {
                self.move_comp_in_transaction(cg, ns - cur, 0, &[]);
            }
        }
        self.graph.commit_transaction();
    }

    // --- where the tempo analysers start ---------------------------------------------------------

    /// The whole beat at or before a time: where a clip's tempo analysis anchors.
    pub fn clip_analysis_start_beat(&self, seconds: f64) -> f64 {
        self.tempo_map().time_to_beat(seconds).floor()
    }

    /// The start of the bar holding a time, in point beats.
    pub fn bar_analysis_start_beat(&self, seconds: f64) -> f64 {
        let tempo = self.tempo_map();
        let meter = self.meter_map();
        let beat = tempo
            .point_beat_for_grid_beat(tempo.time_to_beat(seconds))
            .floor();
        meter.bar_start_beat(meter.bar_for_beat(beat))
    }

    /// The tempo at a time: the analysers' hint.
    pub fn clip_analysis_hint_bpm(&self, seconds: f64) -> f64 {
        let tempo = self.tempo_map();
        tempo.tempo_at(tempo.time_to_beat(seconds))
    }
}

/// Equal within `DBL_MIN` absolutely or one epsilon
/// relatively; exact when either is not finite.
fn approximately_equal(a: f64, b: f64) -> bool {
    if !(a.is_finite() && b.is_finite()) {
        return a == b;
    }
    let diff = (a - b).abs();
    diff <= f64::MIN_POSITIVE || diff <= f64::EPSILON * a.abs().max(b.abs())
}
