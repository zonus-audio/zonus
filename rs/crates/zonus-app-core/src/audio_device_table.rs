//! The all-devices I/O table (the C++ `model/AudioDeviceTable`): one row per device or MIDI port,
//! and the pure folds between those rows and the settings.
//!
//! Audio: the clock master is always an OUTPUT (the `main` row); when its input is on too the
//! device runs combined (one buffer), otherwise the first enabled input is bridged, and every other
//! enabled device is a satellite. MIDI: the settings keep what is switched OFF, so a keyboard
//! plugged in before launch simply works -- stored the other way, a new device would arrive silent
//! with nothing on screen looking wrong.

use crate::audio_settings::AudioSettings;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum RowKind {
    #[default]
    Audio,
    MidiInput,
    MidiOutput,
    /// A heading over the rows that follow, not a device.
    Section,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct DeviceRow {
    pub name: String,
    pub can_input: bool,
    pub can_output: bool,
    pub input_enabled: bool,
    pub output_enabled: bool,
    /// The clock master (an output); at most one enabled-output row.
    pub main: bool,
    pub kind: RowKind,
}

/// What the engine opens: the primary pair (combined when the names are equal) and the satellites.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct DeviceSelection {
    pub input_device: String,
    pub output_device: String,
    pub extra_input_devices: Vec<String>,
    pub extra_output_devices: Vec<String>,
}

fn push_unique(v: &mut Vec<String>, s: &str) {
    if !v.iter().any(|x| x == s) {
        v.push(s.to_string());
    }
}

/// The rows folded into what to open. Only audio rows count: MIDI ports and headings have no clock.
pub fn device_selection_from_rows(rows: &[DeviceRow]) -> DeviceSelection {
    let audio = || rows.iter().filter(|r| r.kind == RowKind::Audio);
    let main = audio()
        .find(|r| r.output_enabled && r.main)
        .or_else(|| audio().find(|r| r.output_enabled));
    let mut sel = DeviceSelection::default();
    if let Some(m) = main {
        sel.output_device = m.name.clone();
    }
    // Combined when the main device also records; otherwise the first enabled input is primary.
    match main.filter(|m| m.input_enabled) {
        Some(m) => sel.input_device = m.name.clone(),
        None => {
            if let Some(r) = audio().find(|r| r.input_enabled) {
                sel.input_device = r.name.clone();
            }
        }
    }
    for r in audio() {
        if r.output_enabled && r.name != sel.output_device {
            push_unique(&mut sel.extra_output_devices, &r.name);
        }
        if r.input_enabled && r.name != sel.input_device {
            push_unique(&mut sel.extra_input_devices, &r.name);
        }
    }
    sel
}

/// The rows for the devices present now, outputs first (a duplex device once); a saved device that
/// is absent has no row.
pub fn device_rows_from_settings(
    input_names: &[String],
    output_names: &[String],
    settings: &AudioSettings,
) -> Vec<DeviceRow> {
    let mut order: Vec<String> = Vec::new();
    for n in output_names.iter().chain(input_names) {
        push_unique(&mut order, n);
    }
    order
        .into_iter()
        .map(|name| DeviceRow {
            can_output: output_names.contains(&name),
            can_input: input_names.contains(&name),
            output_enabled: name == settings.output_device
                || settings.extra_output_devices.contains(&name),
            input_enabled: name == settings.input_device
                || settings.extra_input_devices.contains(&name),
            main: !name.is_empty() && name == settings.output_device,
            kind: RowKind::Audio,
            name,
        })
        .collect()
}

fn off_list(settings: &AudioSettings, kind: RowKind) -> &[String] {
    match kind {
        RowKind::MidiInput => &settings.disabled_midi_inputs,
        RowKind::MidiOutput => &settings.disabled_midi_outputs,
        _ => &[],
    }
}

/// The ports of `kind` to open: every one offered that is not switched off.
pub fn enabled_midi_ports(
    available: &[String],
    settings: &AudioSettings,
    kind: RowKind,
) -> Vec<String> {
    let off = off_list(settings, kind);
    available
        .iter()
        .filter(|n| !off.contains(n))
        .cloned()
        .collect()
}

/// One row per port of `kind`, ticked under the column of its direction.
pub fn midi_port_rows_from_settings(
    available: &[String],
    settings: &AudioSettings,
    kind: RowKind,
) -> Vec<DeviceRow> {
    let off = off_list(settings, kind);
    let input = kind == RowKind::MidiInput;
    available
        .iter()
        .map(|name| {
            let on = !off.contains(name);
            DeviceRow {
                name: name.clone(),
                can_input: input,
                can_output: !input,
                input_enabled: input && on,
                output_enabled: !input && on,
                main: false,
                kind,
            }
        })
        .collect()
}

/// The ports to remember as switched off. A remembered name with no row was unplugged, not switched
/// back on, so it keeps its answer.
pub fn disabled_midi_ports_from_rows(
    rows: &[DeviceRow],
    remembered: &[String],
    kind: RowKind,
) -> Vec<String> {
    let input = kind == RowKind::MidiInput;
    let mut off: Vec<String> = rows
        .iter()
        .filter(|r| {
            r.kind == kind
                && !(if input {
                    r.input_enabled
                } else {
                    r.output_enabled
                })
        })
        .map(|r| r.name.clone())
        .collect();
    for name in remembered {
        if !rows.iter().any(|r| r.kind == kind && &r.name == name) {
            push_unique(&mut off, name);
        }
    }
    off
}
