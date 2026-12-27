//! Domain descriptions of the saved project and its live devices.

use std::collections::{BTreeMap, BTreeSet};

use zonus_agent_protocol::*;
use zonus_box::{BoxData, Uuid, Value};
use zonus_engine::runtime_devices::DeviceSet;
use zonus_model::fx_tree::{Kind, Node};
use zonus_model::plugin::PluginRef;
use zonus_model::project::{PathPoint, Project, TrackCaps};
use zonus_model::schema::{key, types};
use zonus_model::tempo_map::{TempoMap, ticks_to_beats};

use super::agent_devices::display;
use super::agent_timeline::marker_description;

pub(super) fn project_description(
    project: &Project,
    devices: Option<&DeviceSet>,
    master_output_bus: String,
    name: Option<&str>,
) -> ProjectDescription {
    let tracks = project.tracks();
    let parents: BTreeSet<_> = tracks.iter().map(|id| project.parent_of(*id)).collect();
    let tempo = project.tempo_map();
    let time = project.time_conv();
    ProjectDescription {
        project_id: project.root(),
        name: name.map(str::to_owned),
        sample_rate_hz: project.sample_rate(),
        master_output_bus,
        output_buses: project
            .output_bus_layout()
            .into_iter()
            .map(|bus| AudioBus {
                name: bus.name,
                channels: bus.width,
            })
            .collect(),
        tempo_beat_offset: tempo.beat_offset(),
        tempo: tempo
            .points()
            .iter()
            .map(|point| TempoPoint {
                beat: tempo.grid_beat_for_point_beat(point.beat),
                bpm: point.bpm,
                ramp_from_previous: point.ramp,
            })
            .collect(),
        meter: project
            .meter_map()
            .points()
            .iter()
            .map(|point| MeterPoint {
                bar: point.bar,
                numerator: point.sig.numerator,
                denominator: point.sig.denominator,
            })
            .collect(),
        markers: project
            .markers()
            .markers()
            .iter()
            .map(|marker| marker_description(time, marker))
            .collect(),
        tracks: tracks
            .into_iter()
            .filter_map(|id| track_description(project, devices, &tempo, id, parents.contains(&id)))
            .collect(),
    }
}

pub(super) fn track_description(
    project: &Project,
    devices: Option<&DeviceSet>,
    tempo: &TempoMap,
    id: Uuid,
    folder: bool,
) -> Option<TrackDescription> {
    let track = project.track_box(id)?;
    let caps = TrackCaps::of(track);
    let parent = project.parent_of(id);
    let mapping = project.track_parent_mapping(id);
    let sends = project
        .sends(id)
        .into_iter()
        .map(|send| Send {
            destination: SendDestination::Track {
                track_id: send.target,
            },
            gain: send.gain,
            pan: send.pan,
            tap: send.tap,
            muted: send.mute,
            phase_inverted: send.phase,
            channels: ChannelMapping {
                source_first: send.src_first,
                source_count: send.src_count,
                destination_first: send.dst_first,
            },
        })
        .chain(project.hw_sends(id).into_iter().map(|send| Send {
            destination: SendDestination::Hardware { bus: send.bus },
            gain: send.gain,
            pan: send.pan,
            tap: send.tap,
            muted: send.mute,
            phase_inverted: send.phase,
            channels: ChannelMapping {
                source_first: send.src_first,
                source_count: send.src_count,
                destination_first: send.dst_first,
            },
        }))
        .collect();
    Some(TrackDescription {
        track_id: id,
        name: project.track_name(id),
        master: caps.is_master(),
        vca: caps.is_vca(),
        folder,
        colour_argb: zonus_model::schema::colour_argb(&track.get(key::COLOUR)),
        channels: project.track_channels(id),
        gain: project.track_gain(id),
        pan: project.track_pan(id),
        muted: track.get(key::MUTED).to_bool(),
        soloed: track.get(key::SOLOED).to_bool(),
        routing: TrackRouting {
            parent_track_id: (!parent.is_nil()).then_some(parent),
            parent_or_master_send: parent_send(track),
            parent_channels: ChannelMapping {
                source_first: mapping.src_first,
                source_count: mapping.count,
                destination_first: mapping.dst_first,
            },
            audio_input_bus: project.track_input_bus(id),
            midi_input: project.track_midi_source(id),
            midi_output: project.track_midi_output(id),
            midi_output_channel: project.track_midi_output_channel(id),
            vca_master_ids: project.vca_masters_of(id),
            sends,
        },
        fx_bypassed: track.get(key::FX_CHAIN_BYPASS).to_bool(),
        fx_trees: project
            .fx_tree_ids(id)
            .into_iter()
            .map(|tree_id| {
                let order = project.fx_order(tree_id);
                let mut layout = project.fx_layout(tree_id, &order);
                zonus_model::fx_tree::normalize(&mut layout, true);
                zonus_model::fx_tree::complete(&mut layout, order.len() as i32);
                FxTree {
                    tree_id,
                    tap: path(project.fx_tree_tap(tree_id)),
                    return_point: path(project.fx_tree_return(tree_id)),
                    enabled: project.is_fx_tree_enabled(tree_id),
                    wet: project.fx_tree_wet(tree_id),
                    layout: fx_node(&layout, &order).unwrap_or(FxNode::Serial {
                        children: Vec::new(),
                    }),
                    devices: order
                        .into_iter()
                        .filter_map(|id| device_summary(project, devices, id))
                        .collect(),
                }
            })
            .collect(),
        clips: clips_on(project, tempo, id),
    })
}

pub(super) fn parent_send(track: &BoxData) -> bool {
    let caps = TrackCaps::of(track);
    caps.carries_audio()
        && !caps.is_master()
        && track.get_ref(key::MASTER_SEND).is_none_or(Value::to_bool)
}

fn path(point: PathPoint) -> FxPathPoint {
    match point {
        PathPoint::PrePan => FxPathPoint::PrePan,
        PathPoint::PostPan => FxPathPoint::PostPan,
        PathPoint::PostFader => FxPathPoint::PostFader,
    }
}

fn fx_node(node: &Node, order: &[Uuid]) -> Option<FxNode> {
    let children = || {
        node.children
            .iter()
            .filter_map(|child| fx_node(child, order))
            .collect()
    };
    Some(match node.kind {
        Kind::Device => FxNode::Device {
            device_id: *order.get(node.device as usize)?,
        },
        Kind::Serial => FxNode::Serial {
            children: children(),
        },
        Kind::Parallel => FxNode::Parallel {
            children: children(),
        },
    })
}

pub(super) fn clips_on(
    project: &Project,
    tempo: &TempoMap,
    track_id: Uuid,
) -> Vec<ClipDescription> {
    let time = project.time_conv();
    let audio_or_comp = |id, kind| {
        let b = project.graph().get_box(id)?;
        let length = if matches!(kind, ClipKind::Comp) {
            zonus_model::boxtime::loop_length(b, &time)
        } else {
            zonus_model::boxtime::length(b, &time)
        };
        Some(ClipDescription {
            clip_id: id,
            kind,
            name: b.get(key::NAME).to_text(),
            start_seconds: time.to_seconds(zonus_model::boxtime::start(b, &time)),
            length_seconds: time.to_seconds(length),
            muted: b.get(key::MUTED).to_bool(),
        })
    };
    let mut clips: Vec<_> = project
        .clip_ids(track_id)
        .into_iter()
        .filter_map(|id| audio_or_comp(id, ClipKind::Audio))
        .chain(
            project
                .comp_group_ids(track_id)
                .into_iter()
                .filter_map(|id| audio_or_comp(id, ClipKind::Comp)),
        )
        .chain(
            project
                .midi_clip_ids(track_id)
                .into_iter()
                .filter_map(|id| {
                    let clip = project.midi_clip(id)?;
                    let seconds = |tick| tempo.beat_to_time(ticks_to_beats(tick));
                    let start_seconds = seconds(clip.timeline_start_tick);
                    Some(ClipDescription {
                        clip_id: id,
                        kind: ClipKind::Midi,
                        name: clip.name,
                        start_seconds,
                        length_seconds: seconds(
                            clip.timeline_start_tick
                                .saturating_add(clip.window_length_ticks),
                        ) - start_seconds,
                        muted: clip.muted,
                    })
                }),
        )
        .collect();
    clips.sort_by(|a, b| a.start_seconds.total_cmp(&b.start_seconds));
    clips
}

pub(super) fn device_summary(
    project: &Project,
    devices: Option<&DeviceSet>,
    id: Uuid,
) -> Option<DeviceSummary> {
    let b = project
        .graph()
        .get_box(id)
        .filter(|b| b.box_type() == types::DEVICE)?;
    let hosted = zonus_model::plugin::is_hosted(b);
    Some(DeviceSummary {
        device_id: id,
        name: project.device_display_name(id),
        identifier: if hosted {
            PluginRef::of(b).unwrap_or_default().key()
        } else {
            b.get(key::DEVICE_ID).to_text()
        },
        hosted,
        bypassed: b.get(key::BYPASS).to_bool(),
        muted: b.get(key::MUTED).to_bool(),
        sidechains: sidechains(project, id),
        missing_reason: devices
            .and_then(|set| set.get(id))
            .and_then(|device| device.missing())
            .map(|info| info.reason.clone()),
    })
}

/// A device's automation lanes by parameter ID, or `mix`, in the order they were made.
pub(super) fn automation_ids(project: &Project, id: Uuid) -> Vec<String> {
    project
        .automation_lanes(id)
        .into_iter()
        .map(|lane| {
            let auto_key = project.automation_key(lane);
            auto_key
                .strip_prefix(key::PARAM_PREFIX)
                .map(str::to_owned)
                .unwrap_or(auto_key)
        })
        .collect()
}

/// The sidechain inputs a device's box feeds, in input order.
pub(super) fn sidechains(project: &Project, id: Uuid) -> Vec<Sidechain> {
    let Some(b) = project.graph().get_box(id) else {
        return Vec::new();
    };
    let mut sidechains: Vec<_> = b
        .properties()
        .filter_map(|(name, _)| {
            let suffix = name.strip_prefix(key::SIDECHAIN_SRC)?;
            let input_index = if suffix.is_empty() {
                0
            } else {
                suffix.parse().ok()?
            };
            let source_track_id = project.device_sidechain_source(id, input_index);
            (name == key::sidechain_src_for(input_index) && !source_track_id.is_nil()).then(|| {
                Sidechain {
                    input_index,
                    source_track_id,
                    tap: project.device_sidechain_tap(id, input_index),
                }
            })
        })
        .collect();
    sidechains.sort_by_key(|edge| edge.input_index);
    sidechains
}

/// A device's parameters, those `wanted` by ID and name.
pub(super) fn parameters(
    project: &Project,
    devices: Option<&DeviceSet>,
    id: Uuid,
    wanted: &dyn Fn(&str, &str) -> bool,
) -> Vec<Parameter> {
    let Some(b) = project.graph().get_box(id) else {
        return Vec::new();
    };
    let mut saved: BTreeMap<_, _> = b
        .properties()
        .filter_map(|(name, value)| {
            let id = name.strip_prefix(key::PARAM_PREFIX)?;
            let stored = match value {
                Value::Int(_) | Value::Double(_) | Value::Bool(_) => value.to_double(),
                _ => return None,
            };
            stored.is_finite().then_some((id, stored))
        })
        .collect();
    let mut parameters = Vec::new();
    if let Some(device) = devices.and_then(|set| set.get(id)) {
        parameters.extend(device.params().iter().filter_map(|p| {
            // Taken either way: what stays in `saved` is a parameter the device does not have.
            let stored = saved.remove(p.key.as_str());
            wanted(&p.key, &p.name).then(|| Parameter {
                id: p.key.clone(),
                name: Some(p.name.clone()).filter(|name| !name.is_empty()),
                min: Some(p.min).filter(|value| value.is_finite()),
                max: Some(p.max).filter(|value| value.is_finite()),
                current: device.param_value(p.id).filter(|value| value.is_finite()),
                stored,
                display: device
                    .instance()
                    .map_or_else(Default::default, |i| display(i, p)),
            })
        }));
    }
    let saved = saved.into_iter().filter(|(id, _)| wanted(id, ""));
    parameters.extend(saved.map(|(id, stored)| Parameter {
        id: id.into(),
        name: None,
        min: None,
        max: None,
        current: None,
        stored: Some(stored),
        display: ParameterDisplay::default(),
    }));
    parameters
}
