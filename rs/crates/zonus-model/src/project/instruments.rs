//! Instrument tracks and multi-output instruments: `addInstrumentTrack` of `ProjectTracks.cpp` and
//! `ProjectInstrumentOutputs.cpp`.
//!
//! An instrument track is a verb, not a track type: the track, the instrument and the three
//! settings that make it playable, in one undo step. What an instrument's outputs are is the
//! running processor's (`DeviceRuntime::processor`).

use zonus_box::{Uuid, uuid_to_string};

use super::{FxPlacement, Project, SendChannels};
use crate::channel_choices::channel_range_label;
use crate::fx_role::Role;
use crate::plugin::PluginRef;
use crate::schema::{self, key};
use crate::timeline::MAX_TRACK_CHANNELS;

/// One output bus of an instrument, placed on the track's channels.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct OutputBusAt {
    pub name: String,
    pub first: i32,
    pub count: i32,
}

/// A track's instrument and its outputs.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct InstrumentOutputs {
    /// Nil when the track has no instrument.
    pub device: Uuid,
    pub device_name: String,
    pub buses: Vec<OutputBusAt>,
    /// Its outputs already have tracks (`allOutputs`).
    pub in_use: bool,
}

/// The buses a processor declares, in order, as many as `max_channels` holds (the first always):
/// `engine::outputBusesOf`. A bus with no channels is skipped.
pub fn output_buses_of(outputs: &[super::OutputBus], max_channels: i32) -> Vec<OutputBusAt> {
    fitting_buses(outputs.iter().map(|b| b.count), max_channels)
        .map(|(i, first, count)| OutputBusAt {
            name: outputs[i].name.clone(),
            first,
            count,
        })
        .collect()
}

/// The rule of [`output_buses_of`] over the buses' channel counts, allocating nothing (the chain
/// lays a device out by it every block): for each bus that fits, its index in `counts`, its first
/// channel and its count.
pub fn fitting_buses(
    counts: impl IntoIterator<Item = i32>,
    max_channels: i32,
) -> impl Iterator<Item = (usize, i32, i32)> {
    let mut first = 0;
    counts
        .into_iter()
        .enumerate()
        .filter(|&(_, count)| count > 0)
        .map_while(move |(i, count)| {
            if first > 0 && first + count > max_channels {
                return None;
            }
            let at = first;
            first += count;
            Some((i, at, count))
        })
}

/// How many track channels the buses cover.
pub fn output_buses_width(buses: &[OutputBusAt]) -> i32 {
    buses.last().map_or(0, |b| b.first + b.count)
}

impl Project {
    /// A new track with the plug-in instrument on it, armed and monitoring, listening to any MIDI
    /// input (a new track hears none): one undo step. Named for the plug-in, or the next default.
    pub fn add_instrument_track(&mut self, plugin: &PluginRef) -> Uuid {
        if self.root_box().is_none() || plugin.is_empty() {
            return Uuid::nil();
        }
        let name = if plugin.name.is_empty() {
            self.next_default_name("Track")
        } else {
            plugin.name.clone()
        };
        self.graph.begin_transaction();
        let root = self.root;
        let track = schema::add_track_raw(&mut self.graph, root, &name, Uuid::nil(), true);
        self.add_plugin_effect_raw(
            track,
            plugin,
            Uuid::nil(),
            FxPlacement::SerialAfter,
            Uuid::nil(),
        );
        self.graph.set(track, key::MIDI_INPUT, "");
        self.graph.set(track, key::ARMED, true);
        self.graph.set(track, key::MONITORING, true);
        self.graph.commit_transaction();
        track
    }

    /// The track's first instrument in its default chain, and the outputs its processor declares.
    pub fn instrument_outputs_of(&self, track: Uuid) -> InstrumentOutputs {
        let mut out = InstrumentOutputs::default();
        if !self
            .caps(track)
            .is_some_and(|c| !c.is_master() && !c.is_vca())
        {
            return out;
        }
        let Some(rt) = self.device_runtime.as_ref() else {
            return out;
        };
        let roles = self.fx_roles_in_tree(track, 0);
        for (role, device) in roles.roles.iter().zip(&roles.devices) {
            if *role != Role::Instrument {
                continue;
            }
            let Some(b) = self.graph.get_box(*device) else {
                continue;
            };
            let Some(facts) = rt.processor(b) else {
                continue;
            };
            out.device = *device;
            out.device_name = facts.name;
            out.buses = output_buses_of(&facts.outputs, MAX_TRACK_CHANNELS);
            out.in_use = b.has(key::ALL_OUTPUTS) && b.get(key::ALL_OUTPUTS).to_bool();
            break;
        }
        out
    }

    /// Whether the instrument's outputs can get tracks of their own, or why not.
    pub fn can_create_tracks_for_instrument_outputs(&self, track: Uuid) -> Result<(), String> {
        if self.track_box(track).is_none() {
            return Err("Select the instrument's track first.".into());
        }
        if self.is_track_edit_locked(track) {
            return Err("The track is frozen.".into());
        }
        // The folder goes AROUND the instrument's track; one holding others would carry them in.
        if self.is_folder(track) {
            return Err("The track is a folder.".into());
        }
        let io = self.instrument_outputs_of(track);
        if io.device.is_nil() {
            return Err("The track has no instrument.".into());
        }
        if io.buses.len() < 2 {
            return Err(format!("\"{}\" has one output.", io.device_name));
        }
        if io.in_use {
            return Err(format!(
                "\"{}\" already uses all its outputs.",
                io.device_name
            ));
        }
        Ok(())
    }

    /// A folder around the instrument's track and a track for each further output, fed by a
    /// pre-fader send of that output's channels (siblings, not children: a send from a parent into
    /// its own child is a loop): one undo step. Returns the folder, then the output tracks.
    pub fn create_tracks_for_instrument_outputs(&mut self, track: Uuid) -> Vec<Uuid> {
        let mut created = Vec::new();
        if self
            .can_create_tracks_for_instrument_outputs(track)
            .is_err()
        {
            return created;
        }
        let io = self.instrument_outputs_of(track);
        let Some(tb) = self.track_box(track) else {
            return created;
        };
        let width = output_buses_width(&io.buses);
        let parent = self.parent_of(track);
        let colour = tb.get_ref(key::COLOUR).cloned();
        let track_width = schema::track_width_of(tb);

        // Named against the tracks as they are before this step (C++ asked its running tracks,
        // which do not see this step's until it commits). A bus named like another is told apart
        // by its channels.
        let folder_name = self.unique_track_name(&io.device_name);
        let sibling_names: Vec<String> = io.buses[1..]
            .iter()
            .map(|bus| {
                let same = io.buses.iter().filter(|o| o.name == bus.name).count();
                let label = if same > 1 {
                    format!("{} {}", bus.name, channel_range_label(bus.first, bus.count))
                } else {
                    bus.name.clone()
                };
                self.unique_track_name(&format!("{} {label}", io.device_name))
            })
            .collect();

        self.graph.begin_transaction();
        self.graph.set(io.device, key::ALL_OUTPUTS, true);
        if width > track_width {
            self.graph.set(track, key::CHANNELS, width);
        }
        // The instrument feeds its folder the main out alone; every other output leaves by a send.
        self.graph.set(track, key::PARENT_COUNT, io.buses[0].count);

        let root = self.root;
        let folder = schema::add_track_raw(&mut self.graph, root, &folder_name, parent, true);
        if let Some(c) = colour {
            self.graph.set(folder, key::COLOUR, c);
        }
        self.graph.set(track, key::PARENT, uuid_to_string(folder));
        created.push(folder);
        let siblings: Vec<Uuid> = sibling_names
            .iter()
            .map(|n| schema::add_track_raw(&mut self.graph, root, n, folder, true))
            .collect();
        created.extend(&siblings);

        // The folder where the instrument was, then the instrument, then its outputs in bus order.
        let index_of = |p: &Project| {
            p.root_box()
                .map(|r| schema::child_ids(r, key::TRACKS))
                .and_then(|ids| ids.iter().position(|u| *u == track))
                .map_or(-1, |i| i as i64)
        };
        let at = index_of(self);
        self.place_tracks_at(&[folder], at);
        let at = index_of(self) + 1;
        self.place_tracks_at(&siblings, at);

        for (sibling, bus) in siblings.iter().zip(&io.buses[1..]) {
            self.add_send(
                track,
                *sibling,
                1.0,
                true,
                0.0,
                SendChannels {
                    src_first: bus.first,
                    src_count: bus.count,
                    dst_first: 0,
                },
            );
        }
        self.graph.commit_transaction();
        created
    }
}
