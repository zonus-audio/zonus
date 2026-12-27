//! The lanes a MIDI controller is bound to, onto their runtime track (the capture half of the C++
//! `Project::reconcileAutomation`): each takes its controller out of the track's stream, plays the
//! lane's target live while it moves (`LiveControl`), and fills the input the model's write pass
//! reads (`Project::pump_cc_written_lanes`).
//!
//! Decided here, where every lane's target is resolved, so the render, the pump and the live hold
//! cannot disagree about which knob drives what. A lane whose target cannot be resolved -- its
//! device is not built -- is still captured, so its controller leaves the stream; it plays nothing.

use std::sync::Arc;

use zonus_box::{BoxData, Uuid};
use zonus_model::automation_target::AutoMode;
use zonus_model::project::Project;
use zonus_model::schema::{self, key, types};

use crate::automation::{CcCapture, CcInput, Hold, LiveControl, ParamScale, Target};
use crate::runtime_devices::DeviceSet;
use crate::track::Track;

/// What the lane drives on `t`, or none when it cannot be resolved.
fn lane_target(
    project: &Project,
    lane: Uuid,
    track_box: &BoxData,
    t: &Track,
    devices: &DeviceSet,
) -> Option<Target> {
    let owner = project.automation_owner_of(lane);
    let k = project.automation_key(lane);
    if owner == track_box.id() {
        return crate::runtime_automation::track_target_of(&k, t.sends());
    }
    let trees = schema::child_ids(track_box, key::FX_TREES);
    if let Some(tree) = trees.iter().position(|id| *id == owner) {
        return (k == key::WET).then_some(Target::TreeWet { tree });
    }
    let ob = project.graph().get_box(owner)?;
    if ob.box_type() != types::DEVICE {
        return None;
    }
    let tree = (0..t.num_fx_trees()).find(|i| {
        t.fx_tree_graph(*i)
            .is_some_and(|g| g.index_for_box_id(owner) >= 0)
    })?;
    let device = t.fx_tree_graph(tree)?.index_for_box_id(owner) as usize;
    if k == key::MIX {
        return Some(Target::DeviceMix { tree, device });
    }
    let param = k.strip_prefix(key::PARAM_PREFIX)?;
    let made = devices.get(owner)?;
    let p = made.params().iter().find(|p| p.key == param)?;
    let scale = if made.hosted {
        ParamScale::Normalised {
            min: p.min,
            max: p.max,
            stepped: p.flags.stepped,
        }
    } else {
        ParamScale::Plain
    };
    Some(Target::DeviceParam {
        tree,
        device,
        param: p.id,
        scale,
    })
}

/// Every lane under the track (its own, its trees', its devices') with a source controller, as a
/// capture.
pub(crate) fn cc_captures(
    project: &Project,
    track_box: &BoxData,
    t: &Track,
    devices: &DeviceSet,
) -> Vec<CcCapture> {
    project
        .track_automation_lanes(track_box.id())
        .into_iter()
        .filter_map(|lane| {
            let cc = project.automation_source_cc(lane);
            if cc < 0 {
                return None;
            }
            let input = Arc::new(CcInput::new(cc, lane));
            let target = lane_target(project, lane, track_box, t, devices);
            let mut live = LiveControl::new(target.unwrap_or(Target::TrackGain));
            if target.is_some() {
                let mode = project.automation_mode(lane);
                let enabled = project.is_automation_enabled(lane);
                live.armed = mode != AutoMode::Read && enabled;
                live.hold = if mode == AutoMode::Touch {
                    Hold::Touch
                } else {
                    Hold::Latch
                };
                live.envelope_in_force = enabled
                    && !project.is_writing_automation(lane)
                    && !project.automation_curve(lane).is_empty();
                let owner = project.automation_owner_of(lane);
                live.value_range =
                    project.automation_controller_range(owner, &project.automation_key(lane));
            }
            Some(CcCapture { input, live })
        })
        .collect()
}
