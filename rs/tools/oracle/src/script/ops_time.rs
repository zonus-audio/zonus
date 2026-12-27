//! The `time` ops of the script runner: stretch, warp and follow-tempo; the tempo and meter maps; markers.

use zonus_box::Value;
use zonus_model::timeline::{Marker, MeterPoint, TempoPoint};

use super::*;

impl Runner {
    /// Runs `op` if it is one of these; `Ok(false)` when it is not.
    pub(super) fn run_time(&mut self, name: &str, op: &Value) -> Result<bool, String> {
        match name {
            // --- stretch, warp and follow-tempo ---
            "setClipStretchRatio" => self
                .p
                .set_clip_stretch_ratio(self.box_arg(op, "clip")?, num(op, "ratio")),
            "setClipTranspose" => self
                .p
                .set_clip_transpose(self.box_arg(op, "clip")?, num(op, "value")),
            "setClipPreserveFormants" => self
                .p
                .set_clip_preserve_formants(self.box_arg(op, "clip")?, flag(op, "value")),
            "stretchClipToLength" => self
                .p
                .stretch_clip_to_length(self.box_arg(op, "clip")?, i64_(op, "length")),
            "setClipNativeTempo" => self
                .p
                .set_clip_native_tempo(self.box_arg(op, "clip")?, num(op, "bpm")),
            "stretchClipToTempo" => {
                let _ = self
                    .p
                    .stretch_clip_to_tempo(self.box_arg(op, "clip")?, num(op, "bpm"));
            }
            "resetClipTimeAndPitch" => self.p.reset_clip_time_and_pitch(self.box_arg(op, "clip")?),
            "setClipFollowTempo" => {
                let _ = self
                    .p
                    .set_clip_follow_tempo(self.box_arg(op, "clip")?, flag(op, "value"));
            }
            "setCompFollowTempo" => {
                let _ = self
                    .p
                    .set_comp_follow_tempo(self.box_arg(op, "comp")?, flag(op, "value"));
            }
            "addWarpMarker" => {
                self.p
                    .add_warp_marker(self.box_arg(op, "clip")?, i64_(op, "source"));
            }
            "addWarpMarkerAtOutput" => {
                self.p
                    .add_warp_marker_at_output(self.box_arg(op, "clip")?, i64_(op, "output"));
            }
            "moveWarpMarker" => {
                let c = self.box_arg(op, "clip")?;
                self.p
                    .move_warp_marker(c, int(op, "index"), i64_(op, "dst"));
            }
            "removeWarpMarker" => self
                .p
                .remove_warp_marker(self.box_arg(op, "clip")?, int(op, "index")),
            "removeWarpMarkerNear" => {
                let c = self.box_arg(op, "clip")?;
                self.p
                    .remove_warp_marker_near(c, i64_(op, "output"), i64_(op, "tolerance"));
            }
            "clearWarpMarkers" => self.p.clear_warp_markers(self.box_arg(op, "clip")?),
            "setDraftStretchWhileEditing" => {
                self.p.set_draft_stretch_while_editing(flag(op, "value"))
            }
            "setCachingStretchRenders" => self.p.set_caching_stretch_renders(flag(op, "value")),
            "setRealtimeStretchFiner" => self.p.set_realtime_stretch_finer(flag(op, "value")),
            "setFollowTempoRealtime" => self.p.set_follow_tempo_realtime(flag(op, "value")),
            // --- tempo ---
            "setTempoPoints" | "setTempoPointsFromClip" => {
                let pts: Vec<TempoPoint> = op
                    .get("points")
                    .as_array()
                    .unwrap_or(&[])
                    .iter()
                    .map(|v| TempoPoint {
                        beat: v.get("beat").to_double(),
                        bpm: v.get("bpm").to_double(),
                        ramp: if v.has_property("ramp") {
                            v.get("ramp").to_bool()
                        } else {
                            true
                        },
                    })
                    .collect();
                if name == "setTempoPoints" {
                    self.p.set_tempo_points(pts);
                } else {
                    self.p
                        .set_tempo_points_from_clip(pts, num(op, "firstSeconds"));
                }
            }
            "setGridBeatOffset" => self.p.set_grid_beat_offset(num(op, "value")),
            "setTempo" => self.p.set_tempo(num(op, "bpm")),
            "addTempoPoint" => {
                let ramp = if op.has_property("ramp") {
                    flag(op, "ramp")
                } else {
                    true
                };
                self.p
                    .add_tempo_point(num(op, "beat"), num(op, "bpm"), ramp);
            }
            "addTempoPointAtTime" => self.p.add_tempo_point_at_time(num(op, "seconds")),
            "removeTempoPoint" => self.p.remove_tempo_point(int(op, "index")),
            "setTempoPointBpm" => self.p.set_tempo_point_bpm(int(op, "index"), num(op, "bpm")),
            "setTempoPointRamp" => self
                .p
                .set_tempo_point_ramp(int(op, "index"), flag(op, "ramp")),
            "moveTempoPoint" => {
                self.p
                    .move_tempo_point(int(op, "index"), num(op, "beat"), num(op, "bpm"))
            }
            "setTempoPoint" => {
                self.p.set_tempo_point(
                    int(op, "index"),
                    num(op, "beat"),
                    num(op, "bpm"),
                    flag(op, "ramp"),
                );
            }
            "removeTempoPoints"
            | "averageTempoPointsBpm"
            | "mergeTempoPoints"
            | "moveTempoPoints"
            | "snapTempoPointsToGrid" => {
                let idx: Vec<i32> = op
                    .get("indices")
                    .as_array()
                    .unwrap_or(&[])
                    .iter()
                    .map(Value::to_int)
                    .collect();
                match name {
                    "removeTempoPoints" => self.p.remove_tempo_points(&idx),
                    "averageTempoPointsBpm" => self.p.average_tempo_points_bpm(&idx),
                    "mergeTempoPoints" => self.p.merge_tempo_points(&idx),
                    "snapTempoPointsToGrid" => self.p.snap_tempo_points_to_grid(&idx),
                    _ => self
                        .p
                        .move_tempo_points(&idx, num(op, "beatDelta"), num(op, "bpmDelta")),
                }
            }
            // --- meter ---
            "setMeterPoints" => {
                let pts = op
                    .get("points")
                    .as_array()
                    .unwrap_or(&[])
                    .iter()
                    .map(|v| MeterPoint {
                        bar: int(v, "bar"),
                        sig: sig(v),
                    })
                    .collect();
                self.p.set_meter_points(pts);
            }
            "setTimeSignature" => self.p.set_time_signature(sig(op)),
            "addMeterPoint" => self.p.add_meter_point(int(op, "bar"), sig(op)),
            "removeMeterPoint" => self.p.remove_meter_point(int(op, "index")),
            "setMeterPoint" => self
                .p
                .set_meter_point(int(op, "index"), int(op, "bar"), sig(op)),
            "quantizeStarts" => {
                let (clips, comps) = (self.box_list(op, "clips")?, self.box_list(op, "comps")?);
                self.p.quantize_starts(&clips, &comps, num(op, "step"));
            }
            // --- markers ---
            "setMarkers" => {
                let list = op
                    .get("markers")
                    .as_array()
                    .unwrap_or(&[])
                    .iter()
                    .map(|v| Marker {
                        start: i64_(v, "start"),
                        length: i64_(v, "length"),
                        name: text(v, "name"),
                        colour: i64_(v, "argb") as u32,
                    })
                    .collect();
                self.p.set_markers(list);
            }
            "addMarker" => {
                self.p.add_marker(
                    i64_(op, "start"),
                    &text(op, "name"),
                    i64_(op, "argb") as u32,
                    i64_(op, "length"),
                );
            }
            "removeMarker" => self.p.remove_marker(int(op, "index")),
            "moveMarker" => self.p.move_marker(int(op, "index"), i64_(op, "start")),
            "renameMarker" => self.p.rename_marker(int(op, "index"), &text(op, "name")),
            "setMarkerColour" => self
                .p
                .set_marker_colour(int(op, "index"), i64_(op, "argb") as u32),
            "setMarkerRegion" => {
                self.p
                    .set_marker_region(int(op, "index"), i64_(op, "start"), i64_(op, "length"))
            }
            "removeMarkers" | "moveMarkers" => {
                let idx: Vec<i32> = op
                    .get("indices")
                    .as_array()
                    .unwrap_or(&[])
                    .iter()
                    .map(Value::to_int)
                    .collect();
                if name == "removeMarkers" {
                    self.p.remove_markers(&idx);
                } else {
                    self.p.move_markers(&idx, i64_(op, "delta"));
                }
            }
            _ => return Ok(false),
        }
        Ok(true)
    }
}
