//! The machine's busses and the project's (the C++ `app/AudioRouting`): a project carries its bus
//! SET (names and widths) so it travels; the physical binding stays per machine in
//! `settings.json`. The engine side of a device change -- setting the master's and the click's
//! outputs -- is the shell's, from the channels these resolve.

use zonus_model::bus_bindings::BusBindings;
use zonus_model::bus_layout::LogicalBus;
use zonus_model::project::Project;

use crate::audio_settings::{AudioBus, AudioSettings};

/// The machine's bus set copied INTO the project before a save. View properties, so a save adds
/// nothing to the undo history; not the master bus, which the project owns.
pub fn snapshot_busses_into_project(settings: &AudioSettings, project: &mut Project) {
    let layout = |busses: &[AudioBus]| -> Vec<LogicalBus> {
        busses
            .iter()
            .map(|b| LogicalBus {
                name: b.name.clone(),
                width: b.width(),
            })
            .collect()
    };
    project.set_input_bus_layout(&layout(&settings.input_busses));
    project.set_output_bus_layout(&layout(&settings.output_busses));
}

/// The bus the master plays into: the PROJECT's choice (one owner, so an undo of it is what the
/// engine plays), else this machine's default.
pub fn effective_master_output_bus(project: &Project, settings: &AudioSettings) -> String {
    let chosen = project.master_output_bus_name();
    if chosen.is_empty() {
        settings.master_output_bus.clone()
    } else {
        chosen
    }
}

/// After a load: an unbound placeholder (channels -1, as wide as it was) for every project bus
/// this machine has no binding for, so the Channels & Busses editor offers it once. NOT the master
/// bus: copying it here made two owners an undo could part. True when the settings changed, and
/// the caller saves them (the C++ saved here).
pub fn merge_project_busses_into_settings(project: &Project, settings: &mut AudioSettings) -> bool {
    let merge = |layout: Vec<LogicalBus>, busses: &mut Vec<AudioBus>| {
        let mut changed = false;
        for lb in layout {
            if !busses.iter().any(|b| b.name == lb.name) {
                busses.push(AudioBus::contiguous(&lb.name, -1, lb.width));
                changed = true;
            }
        }
        changed
    };
    let a = merge(project.input_bus_layout(), &mut settings.input_busses);
    let b = merge(project.output_bus_layout(), &mut settings.output_busses);
    a || b
}

/// The master's device outputs, as wide as its bus (unbound: the first two).
pub fn master_output_channels(project: &Project, settings: &AudioSettings) -> Vec<i32> {
    settings.resolve_output_bus_channels(&effective_master_output_bus(project, settings))
}

/// The click's own outputs; (-1, -1) is the monitor mix. An empty name means the monitor mix, and
/// so does a chosen bus that is not bound: a click nobody hears is worse than one in the usual place.
pub fn metronome_output_channels(settings: &AudioSettings) -> (i32, i32) {
    let name = &settings.metronome_output_bus;
    match settings.find_output_bus(name) {
        Some(bus) if !name.is_empty() && settings.bus_bound(bus) => {
            settings.resolve_output_bus_pair(name)
        }
        _ => (-1, -1),
    }
}

/// Where this machine's bus names are, for the project's runtime (C++ `Project::setAudioSettings`):
/// every BOUND bus's combined channels; a bus whose device is absent, or with no channel yet, is
/// left out and resolves to nothing.
pub fn bus_bindings(settings: &AudioSettings) -> BusBindings {
    let bound = |busses: &[AudioBus]| -> Vec<(String, Vec<i32>)> {
        busses
            .iter()
            .filter(|b| settings.bus_bound(b))
            .map(|b| (b.name.clone(), b.channels.clone()))
            .collect()
    };
    BusBindings {
        inputs: bound(&settings.input_busses),
        outputs: bound(&settings.output_busses),
    }
}
