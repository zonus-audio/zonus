//! The `automation` ops of the script runner: lanes, their points, and their own state.

use zonus_box::Value;
use zonus_model::automation_curve::AutomationPoint;
use zonus_model::automation_target::{self as at, AutoMode};

use super::*;

fn indices(op: &Value) -> Vec<i32> {
    op.get("indices")
        .as_array()
        .unwrap_or(&[])
        .iter()
        .map(Value::to_int)
        .collect()
}

impl Runner {
    /// Runs `op` if it is one of these; `Ok(false)` when it is not.
    pub(super) fn run_automation(&mut self, name: &str, op: &Value) -> Result<bool, String> {
        if name == "addAutomationLane" {
            let owner = self.box_arg(op, "owner")?;
            let k = if op.has_property("sendTarget") {
                let target = self.box_arg(op, "sendTarget")?;
                match text(op, "field").as_str() {
                    "pan" => at::send_pan_key(target),
                    "mute" => at::send_mute_key(target),
                    _ => at::send_gain_key(target),
                }
            } else {
                text(op, "key")
            };
            let id = self.p.add_automation_lane(owner, &k);
            self.bind(op, id);
            return Ok(true);
        }
        if name == "moveAllAutomationLanesToOwnLanes" {
            self.p.move_all_automation_lanes_to_own_lanes();
            return Ok(true);
        }
        if name == "nudgeAutomationLaneHeights" {
            let tracks = self.tracks(op, "tracks")?;
            self.p.nudge_automation_lane_heights(
                &tracks,
                int(op, "delta"),
                int(op, "min"),
                int(op, "max"),
                int(op, "default"),
            );
            return Ok(true);
        }
        if !op.has_property("lane") {
            return Ok(false);
        }
        let lane = self.box_arg(op, "lane")?;
        let p = &mut self.p;
        match name {
            "removeAutomationLane" => {
                p.remove_automation_lane(lane);
            }
            "setAutomationPoints" => {
                let pts = op
                    .get("points")
                    .as_array()
                    .unwrap_or(&[])
                    .iter()
                    .map(|v| AutomationPoint {
                        pos: i64_(v, "pos"),
                        value: num(v, "value"),
                        curve: int(v, "curve"),
                        tension: num(v, "tension"),
                    })
                    .collect();
                p.set_automation_points(lane, pts);
            }
            "addAutomationPoint" => p.add_automation_point(
                lane,
                i64_(op, "pos"),
                num(op, "value"),
                int(op, "curve"),
                num(op, "tension"),
            ),
            "moveAutomationPoint" => {
                p.move_automation_point(lane, int(op, "index"), i64_(op, "pos"), num(op, "value"))
            }
            "moveAutomationPoints" => p.move_automation_points(
                lane,
                &indices(op),
                i64_(op, "deltaPos"),
                num(op, "deltaValue"),
            ),
            "removeAutomationPoints" => p.remove_automation_points(lane, &indices(op)),
            "removeAutomationPoint" => p.remove_automation_point(lane, int(op, "index")),
            "setAutomationPointCurve" => p.set_automation_point_curve(
                lane,
                int(op, "index"),
                int(op, "curve"),
                num(op, "tension"),
            ),
            "setAutomationEnabled" => p.set_automation_enabled(lane, flag(op, "value")),
            "setAutomationSourceCc" => p.set_automation_source_cc(lane, int(op, "value")),
            "setAutomationColour" => p.set_automation_colour(lane, i64_(op, "argb") as u32),
            "setAutomationMode" => {
                p.set_automation_mode(lane, AutoMode::from_stored(int(op, "value")))
            }
            "setAutomationLaneShown" => p.set_automation_lane_shown(lane, flag(op, "value")),
            "setAutomationLaneInTrack" => p.set_automation_lane_in_track(lane, flag(op, "value")),
            "setAutomationLaneHeight" => p.set_automation_lane_height(lane, int(op, "value")),
            _ => return Ok(false),
        }
        Ok(true)
    }
}
