//! The `fx` ops of the script runner: FX trees and devices, through hosted-plugin boxes (a native
//! device's box needs the device).

use std::collections::BTreeMap;

use zonus_box::Value;
use zonus_model::plugin::{DeviceState, PluginRef};
use zonus_model::project::{FxPlacement, PathPoint};

use super::*;

fn point(op: &Value, k: &str) -> PathPoint {
    PathPoint::from_stored(int(op, k))
}

fn placement(op: &Value) -> FxPlacement {
    match int(op, "placement") {
        1 => FxPlacement::Parallel,
        2 => FxPlacement::BranchEnd,
        3 => FxPlacement::StageBefore,
        4 => FxPlacement::StageAfter,
        _ => FxPlacement::SerialAfter,
    }
}

fn params(op: &Value) -> BTreeMap<String, f32> {
    op.get("params")
        .as_object()
        .map(|o| {
            o.iter()
                .map(|(k, v)| (k.to_string(), v.to_double() as f32))
                .collect()
        })
        .unwrap_or_default()
}

impl Runner {
    /// Runs `op` if it is one of these; `Ok(false)` when it is not.
    pub(super) fn run_fx(&mut self, name: &str, op: &Value) -> Result<bool, String> {
        match name {
            "addFxTree" => {
                let t = self.track(op, "track")?;
                let id = self.p.add_fx_tree(
                    t,
                    point(op, "tap"),
                    point(op, "ret"),
                    num(op, "wet") as f32,
                );
                self.bind(op, id);
            }
            "removeFxTree" => {
                let (t, tree) = (self.track(op, "track")?, self.box_arg(op, "tree")?);
                self.p.remove_fx_tree(t, tree);
            }
            "setFxTreeAnchors" => {
                let tree = self.box_arg(op, "tree")?;
                self.p
                    .set_fx_tree_anchors(tree, point(op, "tap"), point(op, "ret"));
            }
            "setFxTreeEnabled" => {
                let tree = self.box_arg(op, "tree")?;
                self.p.set_fx_tree_enabled(tree, flag(op, "value"));
            }
            "setFxTreeWet" => {
                let tree = self.box_arg(op, "tree")?;
                self.p.set_fx_tree_wet(tree, num(op, "value") as f32);
            }
            "addEffect" | "addEffectWithState" => {
                let t = self.track(op, "track")?;
                let (anchor, tree) = (self.box_arg(op, "anchor")?, self.box_arg(op, "tree")?);
                let device = text(op, "device");
                let id = if name == "addEffect" {
                    self.p
                        .add_effect_at(t, &device, anchor, placement(op), tree)
                } else {
                    let state = DeviceState::from_value(op.get("state")).unwrap_or_default();
                    let mix = num(op, "mix") as f32;
                    self.p.add_effect_with_state_at(
                        t,
                        &device,
                        state.data(),
                        mix,
                        anchor,
                        placement(op),
                        tree,
                    )
                };
                self.bind(op, id);
            }
            "addPluginEffect" => {
                let t = self.track(op, "track")?;
                let (anchor, tree) = (self.box_arg(op, "anchor")?, self.box_arg(op, "tree")?);
                let id = self.p.add_plugin_effect_at(
                    t,
                    &PluginRef::from_value(op.get("plugin")).unwrap_or_default(),
                    anchor,
                    placement(op),
                    tree,
                );
                self.bind(op, id);
            }
            "applyFxChain" | "appendFxChain" => {
                let t = self.track(op, "track")?;
                if name == "applyFxChain" {
                    self.p.apply_fx_chain(t, op.get("chain"));
                } else {
                    self.p.append_fx_chain(t, op.get("chain"));
                }
            }
            "copyFxChain" => {
                let (from, to) = (self.track(op, "from")?, self.track(op, "to")?);
                let chain = self.p.fx_chain_to_value(from, &text(op, "name"), &[]);
                if flag(op, "append") {
                    self.p.append_fx_chain(to, &chain);
                } else {
                    self.p.apply_fx_chain(to, &chain);
                }
            }
            "removeEffect" => {
                let (t, d) = (self.track(op, "track")?, self.box_arg(op, "device")?);
                self.p.remove_effect(t, d);
            }
            "moveEffect" => {
                let t = self.track(op, "track")?;
                let (moved, anchor) = (self.box_arg(op, "moved")?, self.box_arg(op, "anchor")?);
                match text(op, "how").as_str() {
                    "serialAfter" => self.p.move_effect_serial_after(t, moved, anchor),
                    "parallel" => self.p.move_effect_parallel(t, moved, anchor),
                    "stageBefore" => self.p.move_effect_stage_before(t, moved, anchor),
                    "stageAfter" => self.p.move_effect_stage_after(t, moved, anchor),
                    "branchEnd" => self.p.move_effect_to_branch_end(t, moved, anchor),
                    _ => return Err("moveEffect: unknown how".into()),
                }
            }
            "setFxChainBypassed" => {
                let t = self.track(op, "track")?;
                self.p.set_fx_chain_bypassed(t, flag(op, "value"));
            }
            _ => {
                let Some(d) = op
                    .has_property("device")
                    .then(|| self.box_arg(op, "device"))
                    .transpose()?
                else {
                    return Ok(false);
                };
                let p = &mut self.p;
                match name {
                    "setEffectMix" => p.set_effect_mix(d, num(op, "value") as f32),
                    "setEffectDryMuted" => p.set_effect_dry_muted(d, flag(op, "value")),
                    "setEffectBypassed" => p.set_effect_bypassed(d, flag(op, "value")),
                    "setEffectMuted" => p.set_effect_muted(d, flag(op, "value")),
                    "setEffectSoloed" => p.set_effect_soloed(d, flag(op, "value")),
                    "setEffectParam" => {
                        p.set_effect_param(d, &text(op, "param"), num(op, "value") as f32)
                    }
                    "seedEffectParam" => {
                        p.seed_effect_param(d, &text(op, "param"), num(op, "value") as f32)
                    }
                    "setEffectParams" => p.set_effect_params(d, &params(op)),
                    "applyDevicePreset" => {
                        p.apply_device_preset(d, &text(op, "preset"), &params(op))
                    }
                    "setEffectMixerPreview" => {
                        p.set_effect_mixer_preview(d, int(op, "height"), flag(op, "graph"))
                    }
                    "clearEffectMixerPreview" => p.clear_effect_mixer_preview(d),
                    "setEffectChannelOffset" => p.set_effect_channel_offset(d, int(op, "value")),
                    "setEffectChannelCount" => p.set_effect_channel_count(d, int(op, "value")),
                    "setEffectWindow" => p.set_effect_window(d, int(op, "first"), int(op, "count")),
                    "setDeviceSidechainSource" => {
                        let src = self.box_arg(op, "source")?;
                        self.p.set_device_sidechain_source(
                            d,
                            int(op, "input"),
                            src,
                            int(op, "tap"),
                        );
                    }
                    _ => return Ok(false),
                }
            }
        }
        Ok(true)
    }
}
