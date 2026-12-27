//! The Audio Settings window's Devices tab (the C++ `DevicesTableComponent`), without its widgets:
//! one table of every audio device and MIDI port under three headings, what a click in it changes,
//! the buffer sizes a row offers, the project's format lists and the status lines.
//!
//! The page edits `AudioSettings` and says what the app must then do ([`DeviceChange`]): reopen
//! the audio devices on a selection, reopen the MIDI ports, or nothing but save. It never touches
//! an engine; the rows are always rebuilt from the settings after a change, so what the table shows
//! is what was stored (C++ `rebuildRows` after `apply`).

use crate::audio_device_table::{
    DeviceRow, DeviceSelection, RowKind, device_rows_from_settings, device_selection_from_rows,
    disabled_midi_ports_from_rows, enabled_midi_ports, midi_port_rows_from_settings,
};
use crate::audio_settings::AudioSettings;

/// The buffer sizes offered for a device that is not open (C++ `kCommonBuffers`).
pub const COMMON_BUFFERS: [i32; 7] = [32, 64, 128, 256, 512, 1024, 2048];
/// The record bit depths offered.
pub const BIT_DEPTHS: [i32; 3] = [16, 24, 32];

/// The table's columns, in order, with their titles and widths (C++ `addColumn`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Column {
    Device,
    In,
    Out,
    Main,
    Buffer,
    InLat,
    OutLat,
}

impl Column {
    pub const ALL: [Column; 7] = [
        Column::Device,
        Column::In,
        Column::Out,
        Column::Main,
        Column::Buffer,
        Column::InLat,
        Column::OutLat,
    ];

    pub fn title(self) -> &'static str {
        match self {
            Column::Device => "Device",
            Column::In => "In",
            Column::Out => "Out",
            Column::Main => "Main",
            Column::Buffer => "Buffer",
            Column::InLat => "In-lat",
            Column::OutLat => "Out-lat",
        }
    }

    pub fn width(self) -> f32 {
        match self {
            Column::Device => 180.0,
            Column::In | Column::Out => 44.0,
            Column::Main => 54.0,
            Column::Buffer => 92.0,
            Column::InLat | Column::OutLat => 72.0,
        }
    }
}

/// What the machine offers now: the drivers, the current driver's devices and the MIDI ports
/// (which the driver has no say in).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct DeviceScan {
    pub drivers: Vec<String>,
    pub driver: String,
    pub inputs: Vec<String>,
    pub outputs: Vec<String>,
    pub midi_inputs: Vec<String>,
    pub midi_outputs: Vec<String>,
}

/// The main device as it runs now.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct OpenDevice {
    pub name: String,
    pub sample_rate: f64,
    pub buffer: i32,
    /// What the device offers; empty when it does not say.
    pub buffer_sizes: Vec<i32>,
    pub sample_rates: Vec<f64>,
    /// The latencies the driver reports, in samples.
    pub input_latency: i32,
    pub output_latency: i32,
}

/// What the app does after a change on the page.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum DeviceChange {
    /// Nothing was changed.
    None,
    /// Only stored values changed (a latency offset, read at record time): save the settings.
    Save,
    /// Open the audio devices on this selection (the primary pair, then the satellites), then
    /// save the settings and re-resolve the busses.
    Audio(DeviceSelection),
    /// Open exactly these MIDI ports, then save the settings.
    Midi {
        inputs: Vec<String>,
        outputs: Vec<String>,
    },
}

/// What one row of the table shows. A heading has a name only; a MIDI port its own direction's
/// box only (no clock, no buffer, no converter delay: blank rather than disabled cells, since a
/// greyed control invites the question how to un-grey it).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RowView {
    pub name: String,
    pub kind: RowKind,
    /// The clock master: its name is drawn in the accent.
    pub main: bool,
    pub input: Option<bool>,
    pub output: Option<bool>,
    /// The Main mark: (chosen, offered as enabled -- its output is on).
    pub main_mark: Option<(bool, bool)>,
    pub buffer: Option<(Vec<String>, usize)>,
    pub input_latency: Option<i32>,
    pub output_latency: Option<i32>,
}

/// The tab's table and what it was built from.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct DevicesPage {
    pub scan: DeviceScan,
    pub rows: Vec<DeviceRow>,
}

impl DevicesPage {
    /// The table for `scan` as `settings` hold it.
    pub fn new(scan: DeviceScan, settings: &AudioSettings) -> Self {
        let mut page = Self {
            scan,
            rows: Vec::new(),
        };
        page.rebuild(settings);
        page
    }

    /// The rows again from `settings`. Headings even over an empty section: "MIDI inputs" with
    /// nothing under it says the app looked and found none; a missing section looks like a missing
    /// feature.
    pub fn rebuild(&mut self, settings: &AudioSettings) {
        let s = &self.scan;
        let heading = |text: &str| DeviceRow {
            name: text.into(),
            kind: RowKind::Section,
            ..DeviceRow::default()
        };
        let mut rows = vec![heading("Audio devices")];
        rows.extend(device_rows_from_settings(&s.inputs, &s.outputs, settings));
        rows.push(heading("MIDI inputs"));
        rows.extend(midi_port_rows_from_settings(
            &s.midi_inputs,
            settings,
            RowKind::MidiInput,
        ));
        rows.push(heading("MIDI outputs"));
        rows.extend(midi_port_rows_from_settings(
            &s.midi_outputs,
            settings,
            RowKind::MidiOutput,
        ));
        self.rows = rows;
    }

    /// Every row as the table shows it.
    pub fn view(&self, settings: &AudioSettings, open: Option<&OpenDevice>) -> Vec<RowView> {
        self.rows
            .iter()
            .enumerate()
            .map(|(i, r)| {
                let audio = r.kind == RowKind::Audio;
                let midi_in = r.kind == RowKind::MidiInput;
                let midi_out = r.kind == RowKind::MidiOutput;
                RowView {
                    name: r.name.clone(),
                    kind: r.kind,
                    main: audio && r.main,
                    input: ((audio && r.can_input) || midi_in).then_some(r.input_enabled),
                    output: ((audio && r.can_output) || midi_out).then_some(r.output_enabled),
                    main_mark: (audio && r.can_output).then_some((r.main, r.output_enabled)),
                    buffer: self.buffer_sizes(i, settings, open).map(|(sizes, index)| {
                        (
                            sizes.iter().map(i32::to_string).collect(),
                            index.unwrap_or(0),
                        )
                    }),
                    input_latency: self.latency_offset(i, true, settings),
                    output_latency: self.latency_offset(i, false, settings),
                }
            })
            .collect()
    }

    /// The MIDI ports to open: every one present that is not switched off. Asked after every scan
    /// as well as after a click, so a port plugged in while the app ran is opened, not just shown
    /// ticked (C++ `reopenMidiPorts`).
    pub fn midi_ports(&self, settings: &AudioSettings) -> DeviceChange {
        DeviceChange::Midi {
            inputs: enabled_midi_ports(&self.scan.midi_inputs, settings, RowKind::MidiInput),
            outputs: enabled_midi_ports(&self.scan.midi_outputs, settings, RowKind::MidiOutput),
        }
    }

    /// A click on `row`'s cell in `column`.
    pub fn click(
        &mut self,
        row: usize,
        column: Column,
        settings: &mut AudioSettings,
    ) -> DeviceChange {
        let Some(r) = self.rows.get_mut(row) else {
            return DeviceChange::None;
        };
        match r.kind {
            RowKind::Section => DeviceChange::None,
            // A MIDI port goes one way, so exactly one column is its own; the other does nothing
            // rather than something odd, and the rest mean nothing without a clock or a buffer.
            RowKind::MidiInput | RowKind::MidiOutput => {
                let input = r.kind == RowKind::MidiInput;
                if column != if input { Column::In } else { Column::Out } {
                    return DeviceChange::None;
                }
                if input {
                    r.input_enabled ^= true;
                } else {
                    r.output_enabled ^= true;
                }
                settings.disabled_midi_inputs = disabled_midi_ports_from_rows(
                    &self.rows,
                    &settings.disabled_midi_inputs,
                    RowKind::MidiInput,
                );
                settings.disabled_midi_outputs = disabled_midi_ports_from_rows(
                    &self.rows,
                    &settings.disabled_midi_outputs,
                    RowKind::MidiOutput,
                );
                self.midi_ports(settings)
            }
            RowKind::Audio => {
                match column {
                    Column::In if r.can_input => r.input_enabled = !r.input_enabled,
                    Column::Out if r.can_output => {
                        r.output_enabled = !r.output_enabled;
                        // Not the clock master when it plays nothing.
                        if !r.output_enabled {
                            r.main = false;
                        }
                    }
                    Column::Main if r.can_output => {
                        for other in &mut self.rows {
                            other.main = false;
                        }
                        let r = &mut self.rows[row];
                        r.main = true;
                        // Picking the main device implies playing through it.
                        r.output_enabled = true;
                    }
                    _ => return DeviceChange::None,
                }
                self.apply(settings)
            }
        }
    }

    /// The rows folded into the settings (C++ `apply`): what to open, stored, and the rows rebuilt
    /// from what was stored.
    pub fn apply(&mut self, settings: &mut AudioSettings) -> DeviceChange {
        let sel = device_selection_from_rows(&self.rows);
        if !self.scan.driver.is_empty() {
            settings.device_type = self.scan.driver.clone();
        }
        settings.input_device = sel.input_device.clone();
        settings.output_device = sel.output_device.clone();
        settings.extra_input_devices = sel.extra_input_devices.clone();
        settings.extra_output_devices = sel.extra_output_devices.clone();
        self.rebuild(settings);
        DeviceChange::Audio(sel)
    }

    /// The buffer sizes `row` offers and the one chosen (C++ `refreshComponentForCell`): the open
    /// device's own, else the common ones; the stored size, else the open device's current one,
    /// put first when the list lacks it. None for a row with no buffer (a MIDI port, a heading).
    pub fn buffer_sizes(
        &self,
        row: usize,
        settings: &AudioSettings,
        open: Option<&OpenDevice>,
    ) -> Option<(Vec<i32>, Option<usize>)> {
        let r = self.rows.get(row).filter(|r| r.kind == RowKind::Audio)?;
        let open_here = open.filter(|o| o.name == r.name);
        let mut sizes = match open_here {
            Some(o) if !o.buffer_sizes.is_empty() => o.buffer_sizes.clone(),
            _ => COMMON_BUFFERS.to_vec(),
        };
        let saved = settings.buffer_size_for(&r.name);
        let current = if saved > 0 {
            Some(saved)
        } else {
            open_here.map(|o| o.buffer)
        };
        if let Some(c) = current
            && !sizes.contains(&c)
        {
            sizes.insert(0, c);
        }
        // Nothing stored and not open: the first is shown.
        let index = current
            .and_then(|c| sizes.iter().position(|s| *s == c))
            .or(Some(0));
        Some((sizes, index))
    }

    /// A buffer size chosen for `row`: stored for its device, then the devices reopened.
    pub fn buffer_chosen(
        &mut self,
        row: usize,
        size: i32,
        settings: &mut AudioSettings,
    ) -> DeviceChange {
        match self.rows.get(row).filter(|r| r.kind == RowKind::Audio) {
            Some(r) => {
                settings.set_buffer_size_for(&r.name.clone(), size);
                self.apply(settings)
            }
            None => DeviceChange::None,
        }
    }

    /// The latency offset `row` shows in its In-lat or Out-lat column; None where it has none.
    pub fn latency_offset(&self, row: usize, input: bool, settings: &AudioSettings) -> Option<i32> {
        let r = self.rows.get(row).filter(|r| r.kind == RowKind::Audio)?;
        match input {
            true if r.can_input => Some(settings.input_latency_offset_for(&r.name)),
            false if r.can_output => Some(settings.output_latency_offset_for(&r.name)),
            _ => None,
        }
    }

    /// A latency offset typed for `row`: stored, nothing reopened (it is read at record time).
    pub fn latency_typed(
        &mut self,
        row: usize,
        input: bool,
        samples: i32,
        settings: &mut AudioSettings,
    ) -> DeviceChange {
        if self.latency_offset(row, input, settings).is_none() {
            return DeviceChange::None;
        }
        let name = self.rows[row].name.clone();
        if input {
            settings.set_input_latency_offset_for(&name, samples);
        } else {
            settings.set_output_latency_offset_for(&name, samples);
        }
        DeviceChange::Save
    }

    /// Whether a round trip can be measured: a main output and at least one enabled input, judged
    /// on the selection rather than the running device, whose channels can lag a change.
    pub fn can_measure(&self) -> bool {
        let sel = device_selection_from_rows(&self.rows);
        !sel.output_device.is_empty()
            && (!sel.input_device.is_empty() || !sel.extra_input_devices.is_empty())
    }

    /// The status under the buttons (C++ `updateStatus`).
    pub fn status(
        &self,
        open: Option<&OpenDevice>,
        settings: &AudioSettings,
        error: &str,
    ) -> String {
        let mut s = if !error.is_empty() {
            format!("Error: {error}")
        } else if let Some(d) = open {
            let (sr, blk) = (d.sample_rate, d.buffer);
            let mut s = format!("Main: {}  @ {} Hz, buffer {blk} smp", d.name, sr as i32);
            // One decimal place.
            let ms = |smp: i32| {
                format!(
                    "{:.1}",
                    if sr > 0.0 {
                        smp as f64 * 1000.0 / sr
                    } else {
                        0.0
                    }
                )
            };
            if sr > 0.0 {
                s += &format!("  (~{} ms)", ms(blk));
            }
            // The driver's figures and this device's own offsets, so the calibration shows (the
            // driver often under-reports: input 0).
            s += &format!(
                "\nReported latency in {} / out {} ms",
                ms(d.input_latency),
                ms(d.output_latency)
            );
            let (i, o) = (
                settings.input_latency_offset_for(&d.name),
                settings.output_latency_offset_for(&d.name),
            );
            if i != 0 || o != 0 {
                s += &format!("  (+offset in {} / out {} ms)", ms(i), ms(o));
            }
            s
        } else {
            "No audio device open.".to_string()
        };
        let sel = device_selection_from_rows(&self.rows);
        let extras = sel.extra_input_devices.len() + sel.extra_output_devices.len();
        if extras > 0 {
            s += &format!("\n{extras} satellite device(s), drift-compensated on their own clocks.");
        }
        s
    }
}

/// The project's sample rates to offer, as whole numbers, and the one chosen: the open device's
/// rates, else the project's own alone.
pub fn sample_rate_choices(open: Option<&OpenDevice>, project_rate: f64) -> (Vec<String>, usize) {
    let current = (project_rate as i32).to_string();
    let mut rates: Vec<String> = open
        .map(|d| {
            d.sample_rates
                .iter()
                .map(|r| (*r as i32).to_string())
                .collect()
        })
        .unwrap_or_default();
    if rates.is_empty() {
        rates.push(current.clone());
    }
    let index = rates.iter().position(|r| *r == current).unwrap_or(0);
    (rates, index)
}

/// The record bit depths to offer and the one chosen.
pub fn bit_depth_choices(bit_depth: i32) -> (Vec<String>, usize) {
    let items = BIT_DEPTHS.iter().map(i32::to_string).collect();
    let index = BIT_DEPTHS.iter().position(|b| *b == bit_depth).unwrap_or(0);
    (items, index)
}

/// The audio-thread counts to offer: Auto first, naming what it
/// gives on this machine, then 1 to `cores`; and the one `setting` (`renderThreads`, 0 Auto) is.
pub fn render_thread_choices(setting: i32, auto: usize, cores: usize) -> (Vec<String>, usize) {
    let mut items = vec![format!("Auto ({auto})")];
    items.extend((1..=cores.max(1)).map(|n| n.to_string()));
    let index = usize::try_from(setting)
        .ok()
        .filter(|n| (1..=cores.max(1)).contains(n))
        .unwrap_or(0);
    (items, index)
}

/// The setting the `index`-th of `render_thread_choices` stands for: 0 for Auto, else the count.
pub fn render_threads_at(index: usize) -> i32 {
    i32::try_from(index).unwrap_or(0)
}

/// The lookaheads to offer for rendering ahead, in ms;
/// 0 is Off.
pub const LOOKAHEADS_MS: [i32; 5] = [0, 50, 100, 200, 500];

/// The lookahead choices, and the one `setting` (`anticipationMs`) is: a value not on the list
/// reads as the nearest one that is.
pub fn lookahead_choices(setting: i32) -> (Vec<String>, usize) {
    let items = LOOKAHEADS_MS
        .iter()
        .map(|ms| match ms {
            0 => "Off".to_string(),
            ms => format!("{ms} ms"),
        })
        .collect();
    let index = (0..LOOKAHEADS_MS.len())
        .min_by_key(|&i| (LOOKAHEADS_MS[i] - setting).abs())
        .unwrap_or(0);
    (items, index)
}

/// The setting the `index`-th of `lookahead_choices` stands for.
pub fn lookahead_at(index: usize) -> i32 {
    LOOKAHEADS_MS.get(index).copied().unwrap_or(0)
}

#[cfg(test)]
mod render_thread_tests {
    use super::*;

    #[test]
    fn auto_comes_first_and_a_count_is_its_own_index() {
        let (items, i) = render_thread_choices(0, 5, 8);
        assert_eq!(items.first().map(String::as_str), Some("Auto (5)"));
        assert_eq!((items.len(), i), (9, 0), "Auto, then 1..8; Auto chosen");
        assert_eq!(render_thread_choices(3, 5, 8).1, 3);
        assert_eq!(
            render_thread_choices(12, 5, 8).1,
            0,
            "more than the machine has reads as Auto"
        );
        assert_eq!((render_threads_at(0), render_threads_at(3)), (0, 3));
    }

    #[test]
    fn the_lookaheads_start_with_off_and_an_odd_value_reads_as_the_nearest() {
        let (items, i) = lookahead_choices(100);
        assert_eq!(items, ["Off", "50 ms", "100 ms", "200 ms", "500 ms"]);
        assert_eq!(i, 2);
        assert_eq!(lookahead_choices(0).1, 0);
        assert_eq!(lookahead_choices(170).1, 3, "170 is nearer 200 than 100");
        assert_eq!((lookahead_at(0), lookahead_at(4)), (0, 500));
    }
}
