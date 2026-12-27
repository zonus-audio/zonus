//! Reads against the project, with optional message-thread facts supplied by the app.

use std::collections::BTreeSet;

use zonus_agent_protocol::*;
use zonus_box::{BoxData, HistoryEdit, Uuid};
use zonus_engine::runtime_devices::DeviceSet;
use zonus_model::project::Project;
use zonus_model::schema::key;

use super::agent_mix::check_mix;
use super::agent_project::{
    automation_ids, clips_on, device_summary, parameters, project_description, track_description,
};
use super::agent_timeline::marker_description;
use crate::audio_routing::effective_master_output_bus;
use crate::audio_settings::AudioSettings;
use crate::command_list::picker_entries;
use crate::commands::{CommandId, NameContext};
use crate::metering_state::MeteringState;
use crate::shell_model::ShellModel;

#[derive(Default)]
pub struct ReadContext<'a> {
    pub project_name: Option<&'a str>,
    pub devices: Option<&'a DeviceSet>,
    pub metering: Option<&'a MeteringState>,
    pub audio_settings: Option<&'a AudioSettings>,
    pub commands: Option<CommandContext<'a>>,
    /// [`tracks_without_instrument`](super::tracks_without_instrument), asked before `devices`
    /// was borrowed.
    pub tracks_without_instrument: Option<&'a [Uuid]>,
}

pub struct CommandContext<'a> {
    pub shell: &'a ShellModel,
    pub names: &'a NameContext,
    pub enabled: &'a dyn Fn(CommandId) -> bool,
}

pub fn read(
    project: &Project,
    request: ReadRequest,
    context: ReadContext<'_>,
) -> Result<ReadResponse, AgentError> {
    if project.graph().is_in_transaction() {
        return Err(AgentError::EditInProgress);
    }
    let devices = context.devices;
    Ok(match request {
        ReadRequest::ListTracks => ReadResponse::ListTracks {
            tracks: project
                .tracks()
                .into_iter()
                .map(|id| track_summary(project, id))
                .collect(),
        },
        ReadRequest::DescribeProject => {
            let output = context.audio_settings.map_or_else(
                || project.master_output_bus_name(),
                |settings| effective_master_output_bus(project, settings),
            );
            ReadResponse::DescribeProject {
                project: project_description(project, devices, output, context.project_name),
            }
        }
        ReadRequest::DescribeTrack { track_id } => {
            let folder = project
                .tracks()
                .into_iter()
                .any(|id| project.parent_of(id) == track_id);
            let track = track_description(project, devices, &project.tempo_map(), track_id, folder)
                .ok_or(AgentError::UnknownTrack { track_id })?;
            ReadResponse::DescribeTrack { track }
        }
        ReadRequest::DescribeDevice { device_id } => {
            let unknown = || AgentError::UnknownDevice { device_id };
            let track_id = project.track_of_device(device_id).ok_or_else(unknown)?;
            let tree_id = project
                .fx_tree_ids(track_id)
                .into_iter()
                .find(|tree| project.fx_order(*tree).contains(&device_id))
                .ok_or_else(unknown)?;
            let device = device_summary(project, devices, device_id).ok_or_else(unknown)?;
            ReadResponse::DescribeDevice {
                device: DeviceDescription {
                    device,
                    track_id,
                    tree_id,
                    parameters: parameters(project, devices, device_id, &|_, _| true),
                    automation: automation_ids(project, device_id),
                },
            }
        }
        ReadRequest::CheckMix => ReadResponse::CheckMix {
            mix: check_mix(
                project,
                devices,
                context.metering,
                context.audio_settings,
                context.tracks_without_instrument,
            ),
        },
        ReadRequest::Find { query } => ReadResponse::Find {
            matches: find(project, devices, query),
        },
        ReadRequest::ListCommands => {
            let context = context.commands.ok_or(AgentError::ReadContextUnavailable)?;
            let commands = picker_entries(context.shell, context.names, &|_| true)
                .into_iter()
                .map(|entry| CommandDescription {
                    id: entry.id.0,
                    name: entry.name,
                    category: entry.category,
                    enabled: (context.enabled)(entry.id),
                    keys: entry.keys.iter().map(|key| key.description()).collect(),
                })
                .collect();
            ReadResponse::ListCommands { commands }
        }
        // It makes devices to read them, which the app does (`device_types`).
        ReadRequest::ListDeviceTypes { .. } => return Err(AgentError::ReadContextUnavailable),
        ReadRequest::HistorySummary => ReadResponse::HistorySummary {
            undo: history(project, false),
            redo: history(project, true),
        },
        ReadRequest::ListRegions => {
            let time = project.time_conv();
            ReadResponse::ListRegions {
                regions: project
                    .markers()
                    .markers()
                    .iter()
                    .filter(|marker| marker.length > 0)
                    .map(|marker| marker_description(time, marker))
                    .collect(),
            }
        }
    })
}

fn track_summary(project: &Project, track_id: Uuid) -> TrackSummary {
    TrackSummary {
        track_id,
        name: project.track_name(track_id),
    }
}

fn find(project: &Project, devices: Option<&DeviceSet>, query: FindQuery) -> Vec<SearchMatch> {
    let contains = |text: &str, query: &str| text.to_lowercase().contains(query);
    let query = match query {
        FindQuery::TrackColour { argb } => {
            return project
                .tracks()
                .into_iter()
                .filter(|&id| {
                    project.track_box(id).is_some_and(|b| {
                        zonus_model::schema::colour_argb(&b.get(key::COLOUR)) == argb
                    })
                })
                .map(|id| SearchMatch::Track {
                    track: track_summary(project, id),
                })
                .collect();
        }
        query => query,
    };
    let mut matches = Vec::new();
    if let FindQuery::Clip { text } = query {
        let query = text.trim().to_lowercase();
        let tempo = project.tempo_map();
        for track_id in project.tracks() {
            matches.extend(
                clips_on(project, &tempo, track_id)
                    .into_iter()
                    .filter(|clip| contains(&clip.name, &query))
                    .map(|clip| SearchMatch::Clip { track_id, clip }),
            );
        }
        return matches;
    }
    let (text, by_parameter) = match query {
        FindQuery::Device { text } => (text, false),
        FindQuery::Parameter { text } => (text, true),
        _ => unreachable!("other searches return above"),
    };
    let query = text.trim().to_lowercase();
    for track_id in project.tracks() {
        for id in project
            .fx_tree_ids(track_id)
            .into_iter()
            .flat_map(|tree| project.fx_order(tree))
        {
            if by_parameter {
                matches.extend(
                    parameters(project, devices, id, &|id, name| {
                        contains(id, &query) || contains(name, &query)
                    })
                    .into_iter()
                    .map(|parameter| SearchMatch::Parameter {
                        track_id,
                        device_id: id,
                        parameter,
                    }),
                );
            } else if let Some(device) = device_summary(project, devices, id)
                && (contains(&device.name, &query) || contains(&device.identifier, &query))
            {
                matches.push(SearchMatch::Device { track_id, device });
            }
        }
    }
    matches
}

fn history(project: &Project, redo: bool) -> Vec<HistoryStep> {
    project
        .graph()
        .history_edits(redo)
        .map(|step| {
            let edits: Vec<_> = step.collect();
            // A box created in the step is described by its Add; the values it was initialised
            // with are part of that Add, not changes of their own.
            let created: BTreeSet<Uuid> = edits
                .iter()
                .filter_map(|edit| match edit {
                    HistoryEdit::Add(b) => Some(b.id()),
                    _ => None,
                })
                .collect();
            let changes: Vec<_> = edits
                .into_iter()
                .filter(|edit| {
                    !matches!(edit, HistoryEdit::Set { box_id, .. } if created.contains(box_id))
                })
                .map(|change| {
                    let (box_id, description) = match change {
                        HistoryEdit::Add(b) => (b.id(), format!("Add {}", box_label(b))),
                        HistoryEdit::Remove(b) => (b.id(), format!("Remove {}", box_label(b))),
                        HistoryEdit::Set {
                            box_id,
                            key: key::NAME,
                            old,
                            new,
                        } => (
                            box_id,
                            format!(
                                "Rename \"{}\" to \"{}\"",
                                old.to_text(),
                                new.to_text()
                            ),
                        ),
                        HistoryEdit::Set { box_id, key, .. } => {
                            let target = project
                                .graph()
                                .get_box(box_id)
                                .map_or_else(|| "box".into(), box_label);
                            let description = if key.is_empty() {
                                format!("Update {target}")
                            } else {
                                format!("Change {} on {target}", words(key))
                            };
                            (box_id, description)
                        }
                    };
                    HistoryChange {
                        box_id,
                        description,
                    }
                })
                .collect();
            let summary = match changes.as_slice() {
                [] => "Empty step".into(),
                [one] => one.description.clone(),
                [first, rest @ ..] => {
                    format!("{} and {} related changes", first.description, rest.len())
                }
            };
            HistoryStep { summary, changes }
        })
        .collect()
}

fn box_label(b: &BoxData) -> String {
    let kind = words(b.box_type());
    let name = b.get(key::NAME).to_text();
    if name.is_empty() {
        kind
    } else {
        format!("{kind} \"{name}\"")
    }
}

fn words(key: &str) -> String {
    let mut text = String::new();
    for (i, ch) in key.chars().enumerate() {
        if ch.is_ascii_uppercase() && i != 0 {
            text.push(' ');
        }
        text.push(ch.to_ascii_lowercase());
    }
    text
}
