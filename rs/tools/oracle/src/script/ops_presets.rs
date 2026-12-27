//! The `presets` ops of the script runner: device presets from the factory bank.

use zonus_box::Value;
use zonus_model::project::FxPlacement;

use super::*;

fn placement(op: &Value) -> FxPlacement {
    match int(op, "placement") {
        1 => FxPlacement::Parallel,
        2 => FxPlacement::BranchEnd,
        3 => FxPlacement::StageBefore,
        4 => FxPlacement::StageAfter,
        _ => FxPlacement::SerialAfter,
    }
}

impl Runner {
    /// Runs `op` if it is one of these; `Ok(false)` when it is not.
    pub(super) fn run_presets(&mut self, name: &str, op: &Value) -> Result<bool, String> {
        match name {
            "loadPreset" => {
                let d = self.box_arg(op, "device")?;
                self.p
                    .load_preset_into(d, &text(op, "preset"), flag(op, "user"));
            }
            "loadPresetOnTrack" => {
                let (t, open) = (self.track(op, "track")?, self.box_list(op, "open")?);
                let target = self.p.preset_target_for(t, &text(op, "deviceId"), &open);
                self.p.load_preset_into(target, &text(op, "preset"), false);
            }
            "addEffectWithPreset" => {
                let t = self.track(op, "track")?;
                let (anchor, tree) = (self.box_arg(op, "anchor")?, self.box_arg(op, "tree")?);
                let id = self.p.add_effect_with_preset_at(
                    t,
                    &text(op, "device"),
                    &text(op, "preset"),
                    flag(op, "user"),
                    anchor,
                    placement(op),
                    tree,
                );
                self.bind(op, id);
            }
            _ => return Ok(false),
        }
        Ok(true)
    }
}
