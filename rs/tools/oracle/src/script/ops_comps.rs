//! The `comps` ops of the script runner: comp groups and takes.

use zonus_box::Value;
use zonus_model::timeline::CompSegment;

use super::*;

impl Runner {
    /// Runs `op` if it is one of these; `Ok(false)` when it is not.
    pub(super) fn run_comps(&mut self, name: &str, op: &Value) -> Result<bool, String> {
        match name {
            // --- comp groups and takes ---
            "addCompGroup" => {
                let t = self.track(op, "track")?;
                let id = self
                    .p
                    .add_comp_group(t, i64_(op, "start"), i64_(op, "length"));
                self.bind(op, id);
            }
            "addTake" => {
                let cg = self.box_arg(op, "comp")?;
                let lane = if op.has_property("lane") {
                    int(op, "lane")
                } else {
                    -1
                };
                let id = self.p.add_take(
                    cg,
                    &text(op, "sourceFile"),
                    i64_(op, "offset"),
                    i64_(op, "length"),
                    &text(op, "name"),
                    lane,
                );
                self.bind(op, id);
            }
            "setActiveTake" => self
                .p
                .set_active_take(self.box_arg(op, "comp")?, int(op, "value")),
            "setCompSegments" => {
                let cg = self.box_arg(op, "comp")?;
                let segs: Vec<CompSegment> = op
                    .get("segments")
                    .as_array()
                    .unwrap_or(&[])
                    .iter()
                    .map(|v| CompSegment {
                        from: v.get("from").to_int64(),
                        to: v.get("to").to_int64(),
                        lane: v.get("lane").to_int(),
                    })
                    .collect();
                self.p.set_comp_segments(cg, &segs);
            }
            "setCompXfade" => self
                .p
                .set_comp_xfade(self.box_arg(op, "comp")?, i64_(op, "samples")),
            "setCompFadeIn" => {
                let cg = self.box_arg(op, "comp")?;
                self.p
                    .set_comp_fade(cg, i64_(op, "length"), int(op, "curve"), true);
            }
            "setCompFadeOut" => {
                let cg = self.box_arg(op, "comp")?;
                self.p
                    .set_comp_fade(cg, i64_(op, "length"), int(op, "curve"), false);
            }
            "setCompMuted" => self
                .p
                .set_comp_muted(self.box_arg(op, "comp")?, flag(op, "value")),
            "setCompGain" => self
                .p
                .set_comp_gain(self.box_arg(op, "comp")?, num(op, "value") as f32),
            "setCompColour" => self
                .p
                .set_comp_colour(self.box_arg(op, "comp")?, i64_(op, "argb") as u32),
            "setCompResultName" => self
                .p
                .set_comp_result_name(self.box_arg(op, "comp")?, &text(op, "name")),
            "setActiveComp" => self
                .p
                .set_active_comp(self.box_arg(op, "comp")?, int(op, "index")),
            "setCompName" => {
                let cg = self.box_arg(op, "comp")?;
                self.p
                    .set_comp_name(cg, int(op, "index"), &text(op, "name"));
            }
            "addComp" => {
                self.p
                    .add_comp(self.box_arg(op, "comp")?, &text(op, "name"));
            }
            "duplicateComp" => {
                let cg = self.box_arg(op, "comp")?;
                self.p
                    .duplicate_comp(cg, int(op, "index"), &text(op, "name"));
            }
            "removeComp" => self
                .p
                .remove_comp(self.box_arg(op, "comp")?, int(op, "index")),
            "setCompExpanded" => self
                .p
                .set_comp_expanded(self.box_arg(op, "comp")?, flag(op, "value")),
            "setCompTakeRowHeight" => self
                .p
                .set_comp_take_row_height(self.box_arg(op, "comp")?, int(op, "px")),
            "setAllCompTakeRowHeights" => self.p.set_all_comp_take_row_heights(int(op, "px")),
            "removeCompGroups" => {
                let cs = self.box_list(op, "comps")?;
                self.p.remove_comp_groups(&cs);
            }
            "removeAllCompGroups" => self.p.remove_all_comp_groups(self.track(op, "track")?),
            "moveComps" => {
                let cs = self.box_list(op, "comps")?;
                self.p
                    .move_comps(&cs, i64_(op, "delta"), i64_(op, "laneDelta"), &[]);
            }
            "moveSelection" => {
                let (cl, cs) = (self.box_list(op, "clips")?, self.box_list(op, "comps")?);
                let midi = self.placements(op, "midi")?;
                self.p.move_selection(
                    &cl,
                    &cs,
                    i64_(op, "delta"),
                    i64_(op, "laneDelta"),
                    &[],
                    &midi,
                );
            }
            "removeSelection" => {
                let (cl, cs) = (self.box_list(op, "clips")?, self.box_list(op, "comps")?);
                self.p.remove_selection(&cl, &cs, int(op, "ripple"));
            }
            "trimComp" => self.p.trim_comp(
                self.box_arg(op, "comp")?,
                i64_(op, "delta"),
                flag(op, "left"),
            ),
            "growCompRegion" => {
                let cg = self.box_arg(op, "comp")?;
                self.p
                    .grow_comp_region(cg, i64_(op, "start"), i64_(op, "end"));
            }
            "splitComp" => {
                let id = self.p.split_comp(self.box_arg(op, "comp")?, i64_(op, "at"));
                self.bind(op, id);
            }
            "duplicateComps" => {
                let cs = self.box_list(op, "comps")?;
                let made = self.p.duplicate_comps(&cs);
                if let Some(first) = made.first() {
                    self.bind(op, *first);
                }
            }
            // Convert to Comp: the clips become the takes of one new comp on the first one's track.
            "clipsToComp" => {
                let clips = self.box_list(op, "clips")?;
                let cg = self.p.clips_to_comp(&clips);
                self.bind(op, cg);
            }
            // A take dragged into another comp, a plain clip dropped onto a comp (the app's
            // `take_edit` and `clip_drag` call these). `newLane`: dropped on the folder's new-row
            // strip, which the app passes as lane -1.
            "moveTakeToComp" => {
                let (t, cg) = (self.box_arg(op, "take")?, self.box_arg(op, "comp")?);
                let id = self
                    .p
                    .move_take_to_comp(t, cg, lane_arg(op), i64_(op, "at"));
                self.bind(op, id);
            }
            "moveClipToCompAsTake" => {
                let (c, cg) = (self.box_arg(op, "clip")?, self.box_arg(op, "comp")?);
                let id = self
                    .p
                    .move_clip_to_comp_as_take(c, cg, lane_arg(op), i64_(op, "at"));
                self.bind(op, id);
            }
            // Names a comp's `index`th take, for a later op.
            "bindTake" => {
                let cg = self.box_arg(op, "comp")?;
                let id = (self.p.take_ids(cg).get(int(op, "index").max(0) as usize))
                    .copied()
                    .unwrap_or_else(Uuid::nil);
                self.bind(op, id);
            }
            "removeTake" => {
                let (cg, t) = (self.box_arg(op, "comp")?, self.box_arg(op, "take")?);
                self.p.remove_take(cg, t);
            }
            "moveTake" => {
                let t = self.box_arg(op, "take")?;
                self.p.move_take(
                    t,
                    int(op, "lane"),
                    i64_(op, "slide"),
                    i64_(op, "trimLeft"),
                    i64_(op, "trimRight"),
                );
            }
            "setTakeEdit" => {
                let t = self.box_arg(op, "take")?;
                self.p.set_take_edit(
                    t,
                    i64_(op, "slide"),
                    i64_(op, "trimLeft"),
                    i64_(op, "trimRight"),
                );
            }
            _ => return Ok(false),
        }
        Ok(true)
    }
}

/// A take move's lane: `lane`, or -1 (a new row) with `newLane`, as the app's new-row strip says.
fn lane_arg(op: &Value) -> i32 {
    if flag(op, "newLane") {
        -1
    } else {
        int(op, "lane")
    }
}
