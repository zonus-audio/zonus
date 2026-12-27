//! A track's envelopes resolved to what they drive (the C++ `Project::reconcileAutomation`): each
//! lane under the track box that is in force -- switched on, not being written and holding points -- becomes a binding
//! of its target and its curve, the curve on the axes the lane draws it on
//! (`Project::automation_curve`), so what is heard is what is drawn. The track's own controls, its
//! sends (by index into the runtime list, resolved from the key's target here and nowhere else)
//! and its MIDI controllers.
//!
//! A lane with a write pass open drives nothing: the hand does.
//!
//! The FX trees' wet and the devices' mix and parameters are `tree_bindings`, once the devices are
//! built: a device's index is its FLAT index in its tree's graph (insertion order, not chain order),
//! asked of the graph rather than counted. Lanes a controller writes are `runtime_cc_captures.rs`.

use std::sync::Arc;

use zonus_box::Uuid;
use zonus_model::automation_target as target;
use zonus_model::project::Project;
use zonus_model::schema::key;

use crate::automation::{AutomationBinding, ParamScale, Target};
use crate::runtime_devices::DeviceSet;
use crate::track::{Send, Track};

/// What the lane keyed `k` on a track drives, given the track's runtime sends.
pub(crate) fn track_target_of(k: &str, sends: &[Send]) -> Option<Target> {
    match k {
        _ if k == key::GAIN => return Some(Target::TrackGain),
        _ if k == key::PAN => return Some(Target::TrackPan),
        _ if k == key::WIDTH => return Some(Target::TrackWidth),
        _ if k == key::MUTED => return Some(Target::TrackMute),
        _ => {}
    }
    if let Some((to, field)) = target::parse_send(k) {
        // A send since removed simply drives nothing.
        let send = sends.iter().position(|s| s.target == to)?;
        return Some(match field {
            target::GAIN_FIELD => Target::SendGain { send },
            target::PAN_FIELD => Target::SendPan { send },
            _ => Target::SendMute { send },
        });
    }
    let cc = target::parse_cc(k);
    (0..128)
        .contains(&cc)
        .then_some(Target::MidiCc { cc: cc as u8 })
}

/// The bindings of the track whose box is `track`, with `sends` its runtime sends.
pub fn track_bindings(project: &Project, track: Uuid, sends: &[Send]) -> Vec<AutomationBinding> {
    project
        .automation_lanes(track)
        .into_iter()
        .filter_map(|lane| {
            let target = track_target_of(&project.automation_key(lane), sends)?;
            // Off, or an open write pass taking the wheel: the manual value stands.
            project
                .automation_lane_in_force(lane)
                .then(|| AutomationBinding {
                    target,
                    curve: Arc::new(project.automation_curve(lane)),
                })
        })
        .collect()
}

/// The binding of the lane keyed `auto_key` on `owner`, when it is in force.
fn binding_in_force(
    project: &Project,
    owner: Uuid,
    auto_key: &str,
    target: Target,
) -> Option<AutomationBinding> {
    let lane = project.find_automation_lane(owner, auto_key);
    (!lane.is_nil() && project.automation_lane_in_force(lane)).then(|| AutomationBinding {
        target,
        curve: Arc::new(project.automation_curve(lane)),
    })
}

/// The bindings of the track's FX trees, in C++'s order: per tree its wet, then per device in the
/// tree's `fx` order its mix and its parameters in the device's own order. `track_box` is the
/// track's box, `t` the runtime track built from it, `devices` the set its devices went into.
pub fn tree_bindings(
    project: &Project,
    track_box: &zonus_box::BoxData,
    t: &Track,
    devices: &DeviceSet,
) -> Vec<AutomationBinding> {
    let mut out = Vec::new();
    for (tree, tree_id) in zonus_model::schema::child_ids(track_box, key::FX_TREES)
        .into_iter()
        .enumerate()
    {
        let Some(host) = project.graph().get_box(tree_id) else {
            continue;
        };
        out.extend(binding_in_force(
            project,
            tree_id,
            key::WET,
            Target::TreeWet { tree },
        ));
        for device_id in zonus_model::schema::child_ids(host, key::FX) {
            let Some(device) = t
                .fx_tree_graph(tree)
                .map(|g| g.index_for_box_id(device_id))
                .filter(|i| *i >= 0)
                .map(|i| i as usize)
            else {
                continue; // the box is there and the runtime device is not
            };
            out.extend(binding_in_force(
                project,
                device_id,
                key::MIX,
                Target::DeviceMix { tree, device },
            ));
            let Some(made) = devices.get(device_id) else {
                continue;
            };
            for p in made.params() {
                let scale = if made.hosted {
                    ParamScale::Normalised {
                        min: p.min,
                        max: p.max,
                        stepped: p.flags.stepped,
                    }
                } else {
                    ParamScale::Plain
                };
                let target = Target::DeviceParam {
                    tree,
                    device,
                    param: p.id,
                    scale,
                };
                out.extend(binding_in_force(
                    project,
                    device_id,
                    &zonus_model::schema::param_key(&p.key),
                    target,
                ));
            }
        }
    }
    out
}
