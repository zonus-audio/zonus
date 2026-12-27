//! The agent's device edits: insert at a place, replace, set parameters, load a file.

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use zonus_agent_protocol::{
    AutomationMapping, DeviceEdit, Dropped, EditingResult, NewDevice, Sidechain, SidechainMapping,
};
use zonus_box::Uuid;
use zonus_model::project::{FxPlacement, Project};
use zonus_model::schema::{key, param_key};
use zonus_plugin_api::PluginInstance;

use super::AgentError;
use super::agent_devices::{DeviceContext, TypeRef, chosen_type, display, type_of};
use super::agent_project::{automation_ids, sidechains};
use super::agent_project_edit::{changes, editable_device, invalid, track};
use crate::plugin_menu::{self, PluginMenuChoice};

/// What becomes of the edits once every one of them worked.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EditRun {
    /// They are taken back: whether they are possible, before anyone is asked to allow them.
    Try,
    Commit,
}

impl EditRun {
    pub(super) fn close(self, project: &mut Project) {
        match self {
            EditRun::Try => project.graph_mut().rollback_transaction(),
            EditRun::Commit => project.graph_mut().commit_transaction(),
        }
    }
}

/// Makes one device edit as its own undo step.
pub fn edit_device(
    project: &mut Project,
    request: DeviceEdit,
    context: &mut DeviceContext<'_>,
    run: EditRun,
) -> Result<EditingResult, AgentError> {
    if project.graph().is_in_transaction() {
        return Err(AgentError::EditInProgress);
    }
    project.graph_mut().begin_transaction();
    let result = edit_device_open(project, request, context);
    match result {
        Ok(_) => run.close(project),
        Err(_) => project.graph_mut().rollback_transaction(),
    }
    result
}

/// The edit inside the caller's transaction, which it rolls back on an error.
pub(super) fn edit_device_open(
    project: &mut Project,
    request: DeviceEdit,
    context: &mut DeviceContext<'_>,
) -> Result<EditingResult, AgentError> {
    let before = changes(project);
    let mut result = EditingResult::default();
    match request {
        DeviceEdit::InsertDevice {
            track_id,
            device_type_id,
            after_device_id,
            before_device_id,
            params,
            bypassed,
        } => {
            let caps = track(project, track_id)?;
            if project.is_track_edit_locked(track_id) {
                return Err(AgentError::EditLocked { id: track_id });
            }
            if !caps.allows_fx() {
                return Err(invalid("This track does not support devices."));
            }
            let place = match (after_device_id, before_device_id) {
                (None, None) => None,
                (Some(anchor), None) => Some((anchor, FxPlacement::SerialAfter)),
                (None, Some(anchor)) => Some((anchor, FxPlacement::SerialBefore)),
                (Some(_), Some(_)) => {
                    return Err(invalid(
                        "Give after_device_id or before_device_id, not both.",
                    ));
                }
            };
            if let Some((anchor, _)) = place
                && editable_device(project, anchor)? != track_id
            {
                return Err(invalid("The anchor device is on another track."));
            }
            let choice = context.choice(&device_type_id)?;
            let values = context.check_new_values(&choice, params.as_ref())?;
            let id = insert(project, track_id, &choice, place)?;
            project.set_effect_params(id, &values);
            if let Some(bypassed) = bypassed {
                project.set_effect_bypassed(id, bypassed);
            }
            result.created_ids.push(id);
        }
        DeviceEdit::ReplaceDevice {
            device_id,
            devices,
            automation,
            sidechains,
        } => {
            let (automation, sidechains) = (
                automation.unwrap_or_default(),
                sidechains.unwrap_or_default(),
            );
            result = replace(
                project,
                context,
                device_id,
                &devices,
                &automation,
                &sidechains,
            )?;
        }
        DeviceEdit::SetParam {
            device_id,
            param_id,
            value,
        } => {
            set_params(
                project,
                context,
                device_id,
                &BTreeMap::from([(param_id, value)]),
            )?;
        }
        DeviceEdit::SetParams { device_id, values } => {
            set_params(project, context, device_id, &values)?;
        }
        DeviceEdit::LoadDeviceFile { device_id, path } => {
            editable_device(project, device_id)?;
            let path = Path::new(&path);
            if !path.is_absolute() {
                return Err(invalid("The file needs an absolute path."));
            }
            let TypeRef::Native(id) =
                type_of(project, device_id).ok_or(AgentError::UnknownDevice { device_id })?
            else {
                return Err(invalid("A plug-in loads files only in its own window."));
            };
            let state = project.device_state(device_id);
            let state = (context.load_file)(&id, path, &state).map_err(invalid)?;
            project.set_device_state(device_id, &state);
        }
    }
    result.changed = before != changes(project);
    Ok(result)
}

fn set_params(
    project: &mut Project,
    context: &mut DeviceContext<'_>,
    device_id: Uuid,
    values: &BTreeMap<String, f64>,
) -> Result<(), AgentError> {
    editable_device(project, device_id)?;
    let values = context.check_values(project, device_id, values)?;
    project.set_effect_params(device_id, &values);
    Ok(())
}

/// The chosen device on the track, at `place` or by the app's own rules.
fn insert(
    project: &mut Project,
    track: Uuid,
    choice: &PluginMenuChoice,
    place: Option<(Uuid, FxPlacement)>,
) -> Result<Uuid, AgentError> {
    let id = match (place, choice) {
        (None, _) => plugin_menu::perform(project, track, choice),
        (Some((anchor, placement)), PluginMenuChoice::AddDevice(device)) => {
            project.add_effect_at(track, &device.id, anchor, placement, Uuid::nil())
        }
        (
            Some((anchor, placement)),
            PluginMenuChoice::AddPlugin(plugin) | PluginMenuChoice::InstrumentOnNewTrack(plugin),
        ) => project.add_plugin_effect_at(track, &plugin.plugin, anchor, placement, Uuid::nil()),
    };
    if id.is_nil() {
        let id = chosen_type(choice).id();
        return Err(invalid(format!("The device {id} is unavailable.")));
    }
    Ok(id)
}

/// Where a lane's values go: on the same values within the new range, or by their place on the range.
struct Axis {
    min: f64,
    max: f64,
    unit: Option<String>,
    stepped: bool,
}

impl Axis {
    const UNIT: Axis = Axis {
        min: 0.0,
        max: 1.0,
        unit: None,
        stepped: false,
    };

    /// The axis a lane on `id` of this device has: a plug-in's values are normalised.
    fn of(instance: &dyn PluginInstance, id: &str, hosted: bool) -> Option<Axis> {
        let infos = instance.params();
        let info = infos.iter().find(|info| info.key == id)?;
        Some(if hosted {
            Axis::UNIT
        } else {
            Axis {
                min: info.min,
                max: info.max,
                unit: display(instance, info).unit,
                stepped: info.flags.stepped,
            }
        })
    }

    fn carry(&self, to: &Axis, value: f64) -> f64 {
        let span = self.max - self.min;
        let same_values = self.unit.is_some() && self.unit == to.unit;
        let value = if same_values || span == 0.0 {
            value
        } else {
            to.min + (value - self.min) / span * (to.max - to.min)
        };
        let value = if to.stepped { value.round() } else { value };
        value.clamp(to.min, to.max)
    }
}

fn replace(
    project: &mut Project,
    context: &mut DeviceContext<'_>,
    old: Uuid,
    devices: &[NewDevice],
    automation: &[AutomationMapping],
    feeds: &[SidechainMapping],
) -> Result<EditingResult, AgentError> {
    let owner = editable_device(project, old)?;
    if devices.is_empty() {
        return Err(invalid(
            "Name at least one new device; remove_device removes one without a replacement.",
        ));
    }
    let mut planned = Vec::new();
    for device in devices {
        let choice = context.choice(&device.device_type_id)?;
        let values = context.check_new_values(&choice, device.params.as_ref())?;
        planned.push((choice, values));
    }
    let new_type = |index: usize| {
        planned
            .get(index)
            .map(|(choice, _)| chosen_type(choice))
            .ok_or_else(|| {
                invalid(format!(
                    "A mapping names device {index}, but there are {}.",
                    planned.len()
                ))
            })
    };

    let (mut sources, mut targets) = (BTreeSet::new(), BTreeSet::new());
    let mut lanes = Vec::new();
    for map in automation {
        let lane = project.find_automation_lane(old, &lane_key(&map.from));
        if lane.is_nil() {
            return Err(invalid(format!(
                "The replaced device has no automation on “{}”.",
                map.from
            )));
        }
        if !sources.insert(&map.from) || !targets.insert((map.to_device, &map.to)) {
            return Err(invalid("Two automation mappings share a lane."));
        }
        let wanted = new_type(map.to_device)?;
        let to = if map.to == key::MIX {
            Axis::UNIT
        } else {
            Axis::of(context.fresh(&wanted)?, &map.to, wanted.hosted()).ok_or_else(|| {
                let id = wanted.id();
                invalid(format!("The device {id} has no parameter “{}”.", map.to))
            })?
        };
        let old_hosted = type_of(project, old).is_some_and(|t| t.hosted());
        let from = if map.from == key::MIX || old_hosted {
            Axis::UNIT
        } else {
            context
                .with_device(project, old, |i| Axis::of(i, &map.from, false))
                .flatten()
                .ok_or_else(|| {
                    invalid(format!(
                        "The range of “{}” is unknown, because the replaced device is missing. \
                         Its automation cannot be carried over.",
                        map.from
                    ))
                })?
        };
        lanes.push((lane, map.to_device, lane_key(&map.to), from, to));
    }

    let held: Vec<Sidechain> = sidechains(project, old);
    let (mut sources, mut targets) = (BTreeSet::new(), BTreeSet::new());
    let mut wires = Vec::new();
    for map in feeds {
        let feed = held
            .iter()
            .find(|feed| feed.input_index == map.from_input)
            .ok_or_else(|| {
                invalid(format!(
                    "The replaced device has no sidechain on input {}.",
                    map.from_input
                ))
            })?;
        if !sources.insert(map.from_input) || !targets.insert((map.to_device, map.to_input)) {
            return Err(invalid("Two sidechain mappings share an input."));
        }
        let wanted = new_type(map.to_device)?;
        let inputs = context.fresh(&wanted)?.audio_ports().inputs.len();
        // Every input port past the main one, as the device window lists them.
        if !(0..inputs.saturating_sub(1) as i32).contains(&map.to_input) {
            return Err(invalid(format!(
                "The device {} has no sidechain input {}.",
                wanted.id(),
                map.to_input
            )));
        }
        wires.push((map.to_device, map.to_input, feed.clone()));
    }

    let dropped = Dropped {
        automation: automation_ids(project, old)
            .into_iter()
            .filter(|id| !automation.iter().any(|map| map.from == *id))
            .collect(),
        sidechains: held
            .iter()
            .filter(|feed| !feeds.iter().any(|map| map.from_input == feed.input_index))
            .cloned()
            .collect(),
        settings: slot_settings(project, old),
    };
    let bypassed = (project.graph().get_box(old)).is_some_and(|b| b.get(key::BYPASS).to_bool());

    let mut created_ids = Vec::new();
    let mut anchor = old;
    for ((choice, values), device) in planned.iter().zip(devices) {
        let id = insert(
            project,
            owner,
            choice,
            Some((anchor, FxPlacement::SerialAfter)),
        )?;
        project.set_effect_params(id, values);
        project.set_effect_bypassed(id, device.bypassed.unwrap_or(bypassed));
        created_ids.push(id);
        anchor = id;
    }
    for (lane, device, auto_key, from, to) in lanes {
        project.carry_automation_lane(lane, created_ids[device], &auto_key, |value| {
            from.carry(&to, value)
        });
    }
    for (device, input, feed) in wires {
        project.set_device_sidechain_source(
            created_ids[device],
            input,
            feed.source_track_id,
            feed.tap,
        );
    }
    project.remove_effect(owner, old);
    Ok(EditingResult {
        created_ids,
        dropped: (dropped != Dropped::default()).then_some(dropped),
        ..EditingResult::default()
    })
}

/// The automation key of a parameter ID, or of the slot's mix.
fn lane_key(id: &str) -> String {
    if id == key::MIX {
        id.into()
    } else {
        param_key(id)
    }
}

/// The settings of a device's slot that are not at their default.
fn slot_settings(project: &Project, device: Uuid) -> Vec<String> {
    let Some(b) = project.graph().get_box(device) else {
        return Vec::new();
    };
    let on = |key: &str| b.get(key).to_bool();
    let mix = b
        .get_ref(key::MIX)
        .is_some_and(|mix| (mix.to_double() - 1.0).abs() > 1.0e-6);
    let window = project.effect_channel_offset(device) != 0
        // Every channel is where a wide device starts.
        || project.effect_channel_count(device) > 0;
    [
        ("mix", mix),
        ("muted", on(key::MUTED)),
        ("soloed", on(key::SOLOED)),
        ("dry_muted", on(key::DRY_MUTE)),
        ("channels", window),
        ("all_outputs", project.effect_all_outputs(device)),
    ]
    .into_iter()
    .filter(|(_, set)| *set)
    .map(|(name, _)| name.into())
    .collect()
}
