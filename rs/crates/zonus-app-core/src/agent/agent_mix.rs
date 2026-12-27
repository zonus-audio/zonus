//! Checks the configured audio paths and reads the mixer's existing latched meters.

use std::collections::{BTreeMap, BTreeSet};

use zonus_agent_protocol::{MixCheck, MixIssue};
use zonus_box::Uuid;
use zonus_engine::runtime_devices::DeviceSet;
use zonus_model::project::{Project, TrackCaps};
use zonus_model::schema::key;

use super::agent_project::parent_send;
use crate::audio_settings::AudioSettings;
use crate::metering_state::MeteringState;

pub(super) fn check_mix(
    project: &Project,
    devices: Option<&DeviceSet>,
    meters: Option<&MeteringState>,
    audio_settings: Option<&AudioSettings>,
    without_instrument: Option<&[Uuid]>,
) -> MixCheck {
    let tracks = project.tracks();
    let master = project.master_track();
    let routes = tracks_with_output(project, &tracks, master, audio_settings);
    let mut issues = Vec::new();
    for track_id in tracks {
        let Some(track) = project.track_box(track_id) else {
            continue;
        };
        let caps = TrackCaps::of(track);
        if !caps.carries_audio() {
            continue;
        }
        if let Some(levels) = meters.map(|m| {
            if caps.is_master() {
                m.output()
            } else {
                m.track(track_id)
            }
        }) {
            let channels: Vec<_> = levels
                .ch
                .iter()
                .take(levels.num_channels)
                .enumerate()
                .filter_map(|(i, level)| level.clip.then_some(i))
                .collect();
            if !channels.is_empty() {
                issues.push(MixIssue::Clipping {
                    track_id,
                    channels,
                    peak_linear: levels.max_peak(),
                });
            }
        }
        if !routes.contains(&track_id) {
            issues.push(MixIssue::NoOutput { track_id });
        }
        let trees = project.fx_tree_ids(track_id);
        // Tree 0 is the default insert chain: empty, it is a plain pass-through.
        for &tree_id in trees.iter().skip(1) {
            if project.is_fx_tree_enabled(tree_id) && project.fx_order(tree_id).is_empty() {
                issues.push(MixIssue::EmptyFxTree { track_id, tree_id });
            }
        }
        if without_instrument.is_some_and(|tracks| tracks.contains(&track_id)) {
            issues.push(MixIssue::NoInstrument { track_id });
        }
        let effects: Vec<_> = trees
            .into_iter()
            .flat_map(|tree| project.fx_order(tree))
            .collect();
        for device_id in effects {
            if let Some(info) = devices
                .and_then(|set| set.get(device_id))
                .and_then(|d| d.missing())
            {
                issues.push(MixIssue::MissingDevice {
                    track_id,
                    device_id,
                    reason: info.reason.clone(),
                });
            }
        }
        if track.get(key::MUTED).to_bool()
            && (project.sends(track_id).iter().any(|send| !send.mute)
                || project.hw_sends(track_id).iter().any(|send| !send.mute))
        {
            issues.push(MixIssue::MutedWithSends { track_id });
        }
    }
    MixCheck {
        metering_available: meters.is_some(),
        device_status_available: devices.is_some(),
        instrument_status_available: without_instrument.is_some(),
        issues,
    }
}

/// Tracks whose MIDI clips no running instrument plays and that send no MIDI to a port. Ask
/// before the playing devices are borrowed for the read: the model asks them which devices run,
/// and a device it cannot ask counts as not heard.
pub fn tracks_without_instrument(project: &Project) -> Vec<Uuid> {
    let clips: Vec<_> = project
        .tracks()
        .into_iter()
        .filter(|&track| project.track_midi_output(track).is_empty())
        .flat_map(|track| project.midi_clip_ids(track))
        .collect();
    project.tracks_without_instrument(&clips)
}

fn tracks_with_output(
    project: &Project,
    tracks: &[Uuid],
    master: Option<Uuid>,
    audio_settings: Option<&AudioSettings>,
) -> BTreeSet<Uuid> {
    let known_buses = project.output_bus_layout();
    let hardware_output = |bus: &str| match audio_settings {
        Some(settings) => settings
            .find_output_bus(bus)
            .is_some_and(|bus| settings.bus_bound(bus)),
        None => known_buses.iter().any(|logical| logical.name == bus),
    };
    // Trace backwards from the master and hardware sends, so a group with its own output
    // disabled also disconnects its children. The visited set handles send cycles.
    let mut callers = BTreeMap::<Uuid, Vec<Uuid>>::new();
    let mut pending: Vec<_> = master.into_iter().collect();
    let audio_track = |id| project.caps(id).is_some_and(|caps| caps.carries_audio());
    for &id in tracks {
        let Some(track) = project.track_box(id) else {
            continue;
        };
        if !TrackCaps::of(track).carries_audio() {
            continue;
        }
        if parent_send(track) {
            let parent = project.parent_of(id);
            if let Some(destination) = Some(parent).filter(|id| audio_track(*id)).or(master) {
                callers.entry(destination).or_default().push(id);
            }
        }
        for send in project
            .sends(id)
            .into_iter()
            .filter(|send| !send.mute && audio_track(send.target))
        {
            callers.entry(send.target).or_default().push(id);
        }
        if project
            .hw_sends(id)
            .iter()
            .any(|send| !send.mute && hardware_output(&send.bus))
        {
            pending.push(id);
        }
    }
    let mut reachable = BTreeSet::new();
    while let Some(id) = pending.pop() {
        if reachable.insert(id)
            && let Some(sources) = callers.remove(&id)
        {
            pending.extend(sources);
        }
    }
    reachable
}
