//! The Audio Settings window's Channels & Busses tab (the C++ `ChannelBusComponent`), without its
//! widgets: for input and output alike, a name per channel of the devices open now, the busses
//! (mono, stereo, any width) with a channel picked for each of their channels, and the master's
//! and the click's output bus.
//!
//! Channels are counted in the combined space: the main device's first, then each satellite's. A
//! channel past what is open belongs to a device that is off; a bus may still point at it, so it
//! stays offered, marked "(absent)", with its remembered name. Every edit goes through
//! [`ChannelBussesPage::edit`], which stores it in `AudioSettings`; the app then saves and
//! re-resolves the routing, as C++ `persistInput` / `persistOutput` did.

use crate::audio_settings::{AudioBus, AudioSettings};

/// The widest bus: as wide as the widest track.
pub const MAX_BUS_WIDTH: i32 = zonus_model::timeline::MAX_TRACK_CHANNELS;

/// One device's channels as its driver names them.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct DeviceChannels {
    pub device: String,
    pub names: Vec<String>,
}

/// The channels open now, each side the main device first, then the satellites in order.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ChannelLayout {
    pub inputs: Vec<DeviceChannels>,
    pub outputs: Vec<DeviceChannels>,
}

/// A channel-name row: "Ch 3", the name (the user's, else the driver's), the driver's own name
/// beside it for reference, and the device it belongs to (a tooltip).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ChannelRow {
    pub caption: String,
    pub name: String,
    pub driver: Option<String>,
    pub device: Option<String>,
}

/// A bus row: its name (drawn as a warning when unbound: its device is absent), one picker per
/// channel with the channel chosen in each (None: not bound yet), and its width.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BusRow {
    pub name: String,
    pub unbound: bool,
    pub picks: Vec<Option<usize>>,
    pub width: i32,
}

/// An edit on one side (`output`) of the tab.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum BusEdit {
    AddMono,
    AddStereo,
    /// A bus `width` channels wide, from the first channel.
    AddMultichannel(i32),
    RenameChannel(usize, String),
    RenameBus(usize, String),
    /// Bus `bus`'s `k`th channel set to `channel` (None: unbound).
    PickChannel {
        bus: usize,
        k: usize,
        channel: Option<usize>,
    },
    SetWidth(usize, i32),
    Remove(usize),
}

/// What the app does beyond saving and re-resolving.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct BusOutcome {
    /// An output bus renamed, from and to: when the project's master names it, the project
    /// follows (a reference kept true, not an edit).
    pub output_renamed: Option<(String, String)>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ChannelBussesPage {
    pub layout: ChannelLayout,
}

fn side(layout: &ChannelLayout, output: bool) -> &[DeviceChannels] {
    if output {
        &layout.outputs
    } else {
        &layout.inputs
    }
}

fn busses_mut(settings: &mut AudioSettings, output: bool) -> &mut Vec<AudioBus> {
    if output {
        &mut settings.output_busses
    } else {
        &mut settings.input_busses
    }
}

fn busses(settings: &AudioSettings, output: bool) -> &[AudioBus] {
    if output {
        &settings.output_busses
    } else {
        &settings.input_busses
    }
}

fn names(settings: &AudioSettings, output: bool) -> &[String] {
    if output {
        &settings.output_channel_names
    } else {
        &settings.input_channel_names
    }
}

fn names_mut(settings: &mut AudioSettings, output: bool) -> &mut Vec<String> {
    if output {
        &mut settings.output_channel_names
    } else {
        &mut settings.input_channel_names
    }
}

impl ChannelBussesPage {
    pub fn new(layout: ChannelLayout) -> Self {
        Self { layout }
    }

    /// The channels a device open now exposes (no padding).
    pub fn present(&self, output: bool) -> usize {
        side(&self.layout, output)
            .iter()
            .map(|d| d.names.len())
            .sum()
    }

    /// The channels the pickers offer: those present, at least two (or as many names as are kept)
    /// when nothing is open, and as far as any bus reaches.
    pub fn count(&self, settings: &AudioSettings, output: bool) -> usize {
        let mut n = self.present(output);
        if n == 0 {
            n = names(settings, output).len().max(2);
        }
        for b in busses(settings, output) {
            for &c in &b.channels {
                if c >= 0 {
                    n = n.max(c as usize + 1);
                }
            }
        }
        n
    }

    /// The driver's own name for a channel: the device that owns it names it, a satellite as the
    /// main device does (its channels used to fall back to "In 3", io-config Phase 3's deferral);
    /// None past the open devices, or where the driver gives none.
    pub fn driver_channel_name(&self, index: usize, output: bool) -> Option<&str> {
        let mut first = 0;
        for d in side(&self.layout, output) {
            if index < first + d.names.len() {
                return Some(d.names[index - first].as_str()).filter(|n| !n.is_empty());
            }
            first += d.names.len();
        }
        None
    }

    /// A channel's name: the user's, else the driver's, else "In 3" / "Out 3".
    pub fn display_name(&self, index: usize, settings: &AudioSettings, output: bool) -> String {
        match names(settings, output).get(index) {
            Some(n) if !n.is_empty() => n.clone(),
            _ => match self.driver_channel_name(index, output) {
                Some(d) => d.to_string(),
                None => format!("{} {}", if output { "Out" } else { "In" }, index + 1),
            },
        }
    }

    /// What a bus picker lists: "3: Guitar", with "  (absent)" past what is open.
    pub fn picker_names(&self, settings: &AudioSettings, output: bool) -> Vec<String> {
        let present = self.present(output);
        (0..self.count(settings, output))
            .map(|i| {
                let mut e = format!("{}: {}", i + 1, self.display_name(i, settings, output));
                if i >= present {
                    e += "  (absent)";
                }
                e
            })
            .collect()
    }

    /// The device and its channel offset owning combined channel `index`.
    fn owner(&self, index: usize, output: bool) -> Option<(usize, &DeviceChannels)> {
        let mut first = 0;
        for (n, d) in side(&self.layout, output).iter().enumerate() {
            if index < first + d.names.len() {
                return Some((n, d));
            }
            first += d.names.len();
        }
        None
    }

    /// The device a bus whose first channel is `index` binds to: the main device, or an input
    /// satellite. An output satellite's channels stay unpinned, so such a bus keeps playing rather
    /// than showing as missing hardware (C++ `deviceForChannel`).
    pub fn device_for_channel(&self, index: Option<usize>, output: bool) -> String {
        match index.and_then(|i| self.owner(i, output)) {
            Some((0, d)) => d.device.clone(),
            Some((_, d)) if !output => d.device.clone(),
            _ => String::new(),
        }
    }

    /// The device a channel belongs to, for its tooltip: output satellites named too.
    pub fn device_label_for_channel(&self, index: usize, output: bool) -> Option<String> {
        self.owner(index, output)
            .map(|(_, d)| d.device.clone())
            .filter(|d| !d.is_empty())
    }

    /// The name rows: one per channel open now; an off device's channels are not edited here.
    pub fn channel_rows(&self, settings: &AudioSettings, output: bool) -> Vec<ChannelRow> {
        (0..self.present(output))
            .map(|i| ChannelRow {
                caption: format!("Ch {}", i + 1),
                name: self.display_name(i, settings, output),
                driver: self.driver_channel_name(i, output).map(str::to_string),
                device: self.device_label_for_channel(i, output),
            })
            .collect()
    }

    /// The bus rows of one side.
    pub fn bus_rows(&self, settings: &AudioSettings, output: bool) -> Vec<BusRow> {
        let offered = self.count(settings, output);
        busses(settings, output)
            .iter()
            .map(|b| BusRow {
                name: b.name.clone(),
                unbound: !settings.bus_bound(b),
                picks: (0..b.width().max(1))
                    .map(|k| {
                        let c = b.channel(k);
                        (c >= 0).then(|| (c as usize).min(offered.saturating_sub(1)))
                    })
                    .collect(),
                width: b.width(),
            })
            .collect()
    }

    /// With no busses on a side and channels open, a mono bus per channel and a stereo bus per
    /// adjacent pair, so the track and master pickers have real choices out of the box. Which
    /// sides were seeded.
    pub fn seed_default_busses(&self, settings: &mut AudioSettings) -> [bool; 2] {
        let mut seeded = [false; 2];
        for (output, done) in [false, true].into_iter().zip(&mut seeded) {
            let n = self.present(output);
            if n == 0 || !busses(settings, output).is_empty() {
                continue;
            }
            let prefix = if output { "Out" } else { "In" };
            let mut list = Vec::new();
            for i in 0..n {
                let mut b = AudioBus::mono(&format!("{prefix} {}", i + 1), i as i32);
                b.device = self.device_for_channel(Some(i), output);
                list.push(b);
            }
            for i in (0..n.saturating_sub(1)).step_by(2) {
                let name = format!("{prefix} {}+{}", i + 1, i + 2);
                let mut b = AudioBus::stereo_pair(&name, i as i32, i as i32 + 1);
                b.device = self.device_for_channel(Some(i), output);
                list.push(b);
            }
            *busses_mut(settings, output) = list;
            self.gc_absent_channel_names(settings, output);
            *done = true;
        }
        seeded
    }

    /// A remembered channel name is dropped once its channel is absent AND no bus points at it;
    /// trailing empties past what is open go too (an open channel keeps its slot for editing).
    pub fn gc_absent_channel_names(&self, settings: &mut AudioSettings, output: bool) {
        let present = self.present(output);
        let referenced: Vec<i32> = busses(settings, output)
            .iter()
            .flat_map(|b| b.channels.iter().copied())
            .collect();
        let list = names_mut(settings, output);
        for (i, n) in list.iter_mut().enumerate().skip(present) {
            if !referenced.contains(&(i as i32)) {
                n.clear();
            }
        }
        while list.len() > present && list.last().is_some_and(String::is_empty) {
            list.pop();
        }
    }

    /// One edit on the `output` side, stored; the absent names collected after it.
    pub fn edit(&self, settings: &mut AudioSettings, output: bool, edit: BusEdit) -> BusOutcome {
        let mut outcome = BusOutcome::default();
        let first_device = self.device_for_channel(Some(0), output);
        let count = busses(settings, output).len();
        let numbered = |prefix: &str| format!("{prefix} {}", count + 1);
        match edit {
            BusEdit::AddMono => {
                let mut b = AudioBus::mono(&numbered(if output { "Out" } else { "Mono" }), 0);
                b.device = first_device;
                busses_mut(settings, output).push(b);
            }
            BusEdit::AddStereo => {
                let second = if self.count(settings, output) > 1 {
                    1
                } else {
                    0
                };
                let mut b = AudioBus::stereo_pair(
                    &numbered(if output { "Out" } else { "Stereo" }),
                    0,
                    second,
                );
                b.device = first_device;
                busses_mut(settings, output).push(b);
            }
            BusEdit::AddMultichannel(width) => {
                let mut b =
                    AudioBus::contiguous(&numbered(if output { "Out" } else { "Multi" }), 0, width);
                b.device = first_device;
                busses_mut(settings, output).push(b);
            }
            BusEdit::RenameChannel(index, name) => {
                let list = names_mut(settings, output);
                if list.len() <= index {
                    list.resize(index + 1, String::new());
                }
                list[index] = name;
            }
            BusEdit::RenameBus(index, name) => {
                let Some(old) = busses(settings, output).get(index).map(|b| b.name.clone()) else {
                    return outcome;
                };
                // The master and the click follow their bus across a rename: both are kept by
                // name, and would dangle on the old one.
                if output {
                    if !settings.master_output_bus.is_empty() && settings.master_output_bus == old {
                        settings.master_output_bus = name.clone();
                    }
                    if !settings.metronome_output_bus.is_empty()
                        && settings.metronome_output_bus == old
                    {
                        settings.metronome_output_bus = name.clone();
                    }
                    outcome.output_renamed = Some((old, name.clone()));
                }
                busses_mut(settings, output)[index].name = name;
            }
            BusEdit::PickChannel { bus, k, channel } => {
                let device = self.device_for_channel(channel, output);
                let Some(b) = busses_mut(settings, output).get_mut(bus) else {
                    return outcome;
                };
                if b.channels.len() <= k {
                    b.channels.resize(k + 1, -1);
                }
                b.channels[k] = channel.map_or(-1, |c| c as i32);
                // The FIRST channel decides which device the bus lives on.
                if k == 0 {
                    b.device = device;
                }
            }
            BusEdit::SetWidth(bus, width) => {
                if let Some(b) = busses_mut(settings, output).get_mut(bus) {
                    b.set_width(width);
                }
            }
            BusEdit::Remove(bus) => {
                let list = busses_mut(settings, output);
                if bus < list.len() {
                    list.remove(bus);
                }
            }
        }
        self.gc_absent_channel_names(settings, output);
        outcome
    }
}

/// The master output bus's choices: "(default: out 1/2)" then every output bus, and the one the
/// master plays into now (`effective`: the project's choice, else this machine's).
pub fn master_bus_choices(settings: &AudioSettings, effective: &str) -> (Vec<String>, usize) {
    bus_choices(settings, "(default: out 1/2)", effective)
}

/// The click's output bus's choices: "(monitor mix)" then every output bus.
pub fn metronome_bus_choices(settings: &AudioSettings) -> (Vec<String>, usize) {
    bus_choices(settings, "(monitor mix)", &settings.metronome_output_bus)
}

fn bus_choices(settings: &AudioSettings, none: &str, chosen: &str) -> (Vec<String>, usize) {
    let mut items = vec![none.to_string()];
    items.extend(settings.output_busses.iter().map(|b| b.name.clone()));
    let index = settings
        .output_busses
        .iter()
        .position(|b| !chosen.is_empty() && b.name == chosen)
        .map_or(0, |i| i + 1);
    (items, index)
}

/// The bus a choice names: "" for the first item (the default, or the monitor mix).
pub fn bus_chosen(settings: &AudioSettings, index: usize) -> String {
    index
        .checked_sub(1)
        .and_then(|i| settings.output_busses.get(i))
        .map(|b| b.name.clone())
        .unwrap_or_default()
}
