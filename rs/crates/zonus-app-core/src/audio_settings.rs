//! The machine-bound audio configuration (the C++ `model::AudioSettings`), in `settings.json`:
//! the devices, the per-device buffer sizes and latency calibration, the busses, the MIDI ports
//! switched off. Read as the C++ app writes it and written the same way (under `io`), with keys it
//! does not know kept, so the two apps share the file.
//!
//! Devices are identified by NAME: a renamed or unplugged device does not match and
//! the defaults apply instead of a failure.

use std::collections::BTreeMap;
use std::path::Path;

use zonus_box::json::{self, Spacing};
use zonus_box::{Object, Value};
use zonus_model::channel_choices::channel_count_from_text;
use zonus_model::timeline::MAX_TRACK_CHANNELS;

pub const SETTINGS_FILE: &str = "settings.json";

/// A device's buffer size (0: its default) and the manual latency offsets added to what its
/// driver reports.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct DevicePrefs {
    pub buffer_size: i32,
    pub input_latency_offset: i32,
    pub output_latency_offset: i32,
}

/// A named group of device channels: what a track records from (input), or a routing target
/// (output). Its width is how many channels it has; the channels are combined-space indices (the
/// primary device, then the satellites) in the order the bus uses them; -1 is not bound yet.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AudioBus {
    pub name: String,
    pub channels: Vec<i32>,
    /// The device it lives on ("" the primary): if that device is absent, the bus stays in the list
    /// unbound rather than dropped or mapped elsewhere.
    pub device: String,
}

impl Default for AudioBus {
    fn default() -> Self {
        Self {
            name: String::new(),
            channels: vec![0],
            device: String::new(),
        }
    }
}

impl AudioBus {
    pub fn mono(name: &str, ch: i32) -> Self {
        Self {
            name: name.into(),
            channels: vec![ch],
            device: String::new(),
        }
    }
    pub fn stereo_pair(name: &str, a: i32, b: i32) -> Self {
        Self {
            name: name.into(),
            channels: vec![a, b],
            device: String::new(),
        }
    }
    /// `width` channels from `first`, or all unbound when `first` is.
    pub fn contiguous(name: &str, first: i32, width: i32) -> Self {
        Self {
            name: name.into(),
            channels: (0..width.max(1))
                .map(|i| if first < 0 { -1 } else { first + i })
                .collect(),
            device: String::new(),
        }
    }
    pub fn width(&self) -> i32 {
        self.channels.len() as i32
    }
    pub fn is_stereo(&self) -> bool {
        self.width() == 2
    }
    /// Channel `i`, or -1 past the width.
    pub fn channel(&self, i: i32) -> i32 {
        usize::try_from(i)
            .ok()
            .and_then(|i| self.channels.get(i).copied())
            .unwrap_or(-1)
    }
    /// `n` wide (1..=the widest track), keeping its channels: growing continues from the last
    /// channel (or stays unbound when that is), shrinking drops from the end.
    pub fn set_width(&mut self, n: i32) {
        let n = n.clamp(1, MAX_TRACK_CHANNELS) as usize;
        if self.channels.is_empty() {
            self.channels.push(-1);
        }
        self.channels.truncate(n);
        while self.channels.len() < n {
            let last = *self.channels.last().unwrap();
            self.channels.push(if last >= 0 { last + 1 } else { -1 });
        }
    }
    /// A width typed by a person: a whole number from 1 to the widest track, else 0.
    pub fn width_from_text(text: &str) -> i32 {
        channel_count_from_text(text, 1, MAX_TRACK_CHANNELS)
    }
    /// Its name, and its width when wider than a pair: "Mics (8 ch)".
    pub fn menu_label(&self) -> String {
        if self.width() > 2 {
            format!("{} ({} ch)", self.name, self.width())
        } else {
            self.name.clone()
        }
    }
}

#[derive(Clone, Debug)]
pub struct AudioSettings {
    pub device_type: String,
    pub input_device: String,
    pub output_device: String,
    /// For NEW projects.
    pub sample_rate: f64,
    /// Before buffer sizes were per device; read and written for an older build.
    pub input_buffer_size: i32,
    pub output_buffer_size: i32,
    /// For NEW projects: 16, 24 or 32.
    pub record_bit_depth: i32,
    pub device_prefs: BTreeMap<String, DevicePrefs>,
    pub input_channel_names: Vec<String>,
    pub output_channel_names: Vec<String>,
    /// An opt-OUT list: a keyboard plugged in for the first time is heard.
    pub disabled_midi_inputs: Vec<String>,
    pub disabled_midi_outputs: Vec<String>,
    /// The satellites, bridged on their own clocks; their channels follow the primary's.
    pub extra_input_devices: Vec<String>,
    pub extra_output_devices: Vec<String>,
    pub input_busses: Vec<AudioBus>,
    pub output_busses: Vec<AudioBus>,
    /// "" the first two outputs.
    pub master_output_bus: String,
    /// Where the click goes: an output bus's name, "" the monitor mix. Per machine, as a bus
    /// binding is.
    pub metronome_output_bus: String,
    /// How many threads render the tracks (the device's own one of them); 0 is Auto, as many as
    /// the machine has performance cores less one. Rust only:
    /// written only when set, so a file at the default is the one the C++ app writes.
    pub render_threads: i32,
    /// How far ahead the chains that can be are rendered, in ms; 0 Off.
    /// Rust only, written only when not the default.
    pub anticipation_ms: i32,
    /// Not stored: the devices open now, so a bus can tell whether its device is here.
    pub available_devices: Vec<String>,
    /// Keys of `io` this version does not know.
    pub others: Vec<(String, Value)>,
    /// Enables the local agent endpoint independently of the audio device settings.
    pub agent_endpoint_enabled: bool,
}

/// Equal when they would write the same file and see the same devices.
impl PartialEq for AudioSettings {
    fn eq(&self, other: &Self) -> bool {
        self.available_devices == other.available_devices
            && json::to_string(&self.to_value(), Spacing::Compact)
                == json::to_string(&other.to_value(), Spacing::Compact)
    }
}

impl Default for AudioSettings {
    fn default() -> Self {
        Self {
            device_type: String::new(),
            input_device: String::new(),
            output_device: String::new(),
            sample_rate: 48000.0,
            input_buffer_size: 0,
            output_buffer_size: 0,
            record_bit_depth: 24,
            device_prefs: BTreeMap::new(),
            input_channel_names: Vec::new(),
            output_channel_names: Vec::new(),
            disabled_midi_inputs: Vec::new(),
            disabled_midi_outputs: Vec::new(),
            extra_input_devices: Vec::new(),
            extra_output_devices: Vec::new(),
            input_busses: Vec::new(),
            output_busses: Vec::new(),
            master_output_bus: String::new(),
            metronome_output_bus: String::new(),
            render_threads: 0,
            anticipation_ms: DEFAULT_ANTICIPATION_MS,
            available_devices: Vec::new(),
            others: Vec::new(),
            agent_endpoint_enabled: false,
        }
    }
}

fn strings(v: &[String]) -> Value {
    v.iter()
        .map(|s| Value::from(s.as_str()))
        .collect::<Vec<_>>()
        .into()
}

fn read_strings(v: &Value) -> Vec<String> {
    v.as_array()
        .map(|a| a.iter().map(Value::to_text).collect())
        .unwrap_or_default()
}

fn busses_to_value(busses: &[AudioBus]) -> Value {
    busses
        .iter()
        .map(|b| {
            Object::new()
                .with("name", b.name.as_str())
                .with(
                    "channels",
                    b.channels
                        .iter()
                        .map(|c| Value::from(*c))
                        .collect::<Vec<_>>(),
                )
                // ...and the pair an older build reads.
                .with("stereo", b.width() >= 2)
                .with("channelA", b.channel(0))
                .with("channelB", if b.width() >= 2 { b.channel(1) } else { -1 })
                .with("device", b.device.as_str())
                .into()
        })
        .collect::<Vec<Value>>()
        .into()
}

fn busses_from_value(v: &Value) -> Vec<AudioBus> {
    v.as_array()
        .map(|a| {
            a.iter()
                .filter_map(|bv| {
                    let name = bv.get("name").to_text();
                    let channels: Vec<i32> = match bv.get("channels").as_array() {
                        Some(c) if !c.is_empty() => c.iter().map(Value::to_int).collect(),
                        // From before busses had a width: mono or stereo, as it said.
                        _ => {
                            let mut c = vec![bv.get("channelA").to_int()];
                            if bv.get("stereo").to_bool() {
                                c.push(bv.get("channelB").to_int());
                            }
                            c
                        }
                    };
                    (!name.is_empty()).then(|| AudioBus {
                        name,
                        channels,
                        device: bv.get("device").to_text(),
                    })
                })
                .collect()
        })
        .unwrap_or_default()
}

const KNOWN: &[&str] = &[
    "deviceType",
    "inputDevice",
    "outputDevice",
    "sampleRate",
    "inputBufferSize",
    "outputBufferSize",
    "recordBitDepth",
    "inputChannelNames",
    "outputChannelNames",
    "disabledMidiInputs",
    "disabledMidiOutputs",
    "extraInputDevices",
    "extraOutputDevices",
    "inputBusses",
    "outputBusses",
    "masterOutputBus",
    "metronomeOutputBus",
    "devicePrefs",
    "renderThreads",
    "anticipationMs",
];

/// The lookahead a machine that never chose one renders with (the person's decision, 2026-10-26).
pub const DEFAULT_ANTICIPATION_MS: i32 = 100;

/// The rate to open a device at for a project at `wanted` Hz: that one when the device offers it,
/// else the nearest it does, the higher of two as near ("if
/// unsupported -> nearest available + a warning"); None when it reports no rates. With the
/// warning to give when it is not the project's.
pub fn device_rate_for(offered: &[u32], wanted: u32) -> Option<(u32, Option<String>)> {
    if offered.contains(&wanted) {
        return Some((wanted, None));
    }
    let near = *offered
        .iter()
        .min_by_key(|r| (r.abs_diff(wanted), std::cmp::Reverse(**r)))?;
    let warning = format!(
        "The audio device does not run at the project's {wanted} Hz, so it runs at {near} Hz: \
         the project plays and records at the device's rate."
    );
    Some((near, Some(warning)))
}

impl AudioSettings {
    pub fn buffer_size_for(&self, device: &str) -> i32 {
        self.device_prefs.get(device).map_or(0, |p| p.buffer_size)
    }
    pub fn input_latency_offset_for(&self, device: &str) -> i32 {
        self.device_prefs
            .get(device)
            .map_or(0, |p| p.input_latency_offset)
    }
    pub fn output_latency_offset_for(&self, device: &str) -> i32 {
        self.device_prefs
            .get(device)
            .map_or(0, |p| p.output_latency_offset)
    }
    fn prefs_mut(&mut self, device: &str) -> Option<&mut DevicePrefs> {
        (!device.is_empty()).then(|| self.device_prefs.entry(device.to_string()).or_default())
    }
    pub fn set_buffer_size_for(&mut self, device: &str, samples: i32) {
        if let Some(p) = self.prefs_mut(device) {
            p.buffer_size = samples;
        }
    }
    pub fn set_input_latency_offset_for(&mut self, device: &str, samples: i32) {
        if let Some(p) = self.prefs_mut(device) {
            p.input_latency_offset = samples;
        }
    }
    pub fn set_output_latency_offset_for(&mut self, device: &str, samples: i32) {
        if let Some(p) = self.prefs_mut(device) {
            p.output_latency_offset = samples;
        }
    }

    pub fn find_input_bus(&self, name: &str) -> Option<&AudioBus> {
        self.input_busses.iter().find(|b| b.name == name)
    }
    pub fn find_output_bus(&self, name: &str) -> Option<&AudioBus> {
        self.output_busses.iter().find(|b| b.name == name)
    }

    /// Bound: it has a channel, and names no device or one open now.
    pub fn bus_bound(&self, bus: &AudioBus) -> bool {
        bus.channel(0) >= 0
            && (bus.device.is_empty() || self.available_devices.contains(&bus.device))
    }

    /// An output bus's combined-output channels, in order; the first two when it is missing or
    /// unbound -- the master must always go somewhere.
    pub fn resolve_output_bus_channels(&self, name: &str) -> Vec<i32> {
        match self.find_output_bus(name) {
            Some(b) if self.bus_bound(b) => b.channels.clone(),
            _ => vec![0, 1],
        }
    }

    /// As a pair, for what is stereo by nature (the click): a mono bus twice, a wider one its first two.
    pub fn resolve_output_bus_pair(&self, name: &str) -> (i32, i32) {
        let c = self.resolve_output_bus_channels(name);
        let left = c.first().copied().unwrap_or(0);
        (left, c.get(1).copied().unwrap_or(left))
    }

    pub fn to_value(&self) -> Value {
        let s = self;
        let prefs: Vec<Value> = s
            .device_prefs
            .iter()
            .map(|(name, p)| {
                Object::new()
                    .with("device", name.as_str())
                    .with("bufferSize", p.buffer_size)
                    .with("inputLatencyOffset", p.input_latency_offset)
                    .with("outputLatencyOffset", p.output_latency_offset)
                    .into()
            })
            .collect();
        let mut io = Object::new()
            .with("deviceType", s.device_type.as_str())
            .with("inputDevice", s.input_device.as_str())
            .with("outputDevice", s.output_device.as_str())
            .with("sampleRate", s.sample_rate)
            .with("inputBufferSize", s.input_buffer_size)
            .with("outputBufferSize", s.output_buffer_size)
            .with("recordBitDepth", s.record_bit_depth)
            .with("inputChannelNames", strings(&s.input_channel_names))
            .with("outputChannelNames", strings(&s.output_channel_names))
            .with("disabledMidiInputs", strings(&s.disabled_midi_inputs))
            .with("disabledMidiOutputs", strings(&s.disabled_midi_outputs))
            .with("extraInputDevices", strings(&s.extra_input_devices))
            .with("extraOutputDevices", strings(&s.extra_output_devices))
            .with("inputBusses", busses_to_value(&s.input_busses))
            .with("outputBusses", busses_to_value(&s.output_busses))
            .with("masterOutputBus", s.master_output_bus.as_str())
            .with("metronomeOutputBus", s.metronome_output_bus.as_str())
            .with("devicePrefs", prefs);
        if s.render_threads != 0 {
            io = io.with("renderThreads", s.render_threads);
        }
        if s.anticipation_ms != DEFAULT_ANTICIPATION_MS {
            io = io.with("anticipationMs", s.anticipation_ms);
        }
        for (k, v) in &s.others {
            io = io.with(k.as_str(), v.clone());
        }
        let mut settings = Object::new().with("io", io);
        if s.agent_endpoint_enabled {
            settings = settings.with("agentEndpointEnabled", true);
        }
        settings.into()
    }

    /// What C++ wrote (an absent key keeps what is here). False without an `io` object.
    pub fn from_value(&mut self, v: &Value) -> bool {
        self.agent_endpoint_enabled = matches!(v.get("agentEndpointEnabled"), Value::Bool(true));
        let io = v.get("io");
        let Some(obj) = io.as_object() else {
            return false;
        };
        let has = |k: &str| io.has_property(k);
        let st = |k: &str, d: &mut String| {
            if has(k) {
                *d = io.get(k).to_text();
            }
        };
        let i = |k: &str, d: &mut i32| {
            if has(k) {
                *d = io.get(k).to_int();
            }
        };
        st("deviceType", &mut self.device_type);
        st("inputDevice", &mut self.input_device);
        st("outputDevice", &mut self.output_device);
        if has("sampleRate") {
            self.sample_rate = io.get("sampleRate").to_double();
        }
        i("inputBufferSize", &mut self.input_buffer_size);
        i("outputBufferSize", &mut self.output_buffer_size);
        i("recordBitDepth", &mut self.record_bit_depth);
        self.render_threads = io.get("renderThreads").to_int().max(0);
        self.anticipation_ms = if has("anticipationMs") {
            io.get("anticipationMs").to_int().max(0)
        } else {
            DEFAULT_ANTICIPATION_MS
        };
        self.input_channel_names = read_strings(io.get("inputChannelNames"));
        self.output_channel_names = read_strings(io.get("outputChannelNames"));
        self.disabled_midi_inputs = read_strings(io.get("disabledMidiInputs"));
        self.disabled_midi_outputs = read_strings(io.get("disabledMidiOutputs"));
        self.extra_input_devices = read_strings(io.get("extraInputDevices"));
        self.extra_output_devices = read_strings(io.get("extraOutputDevices"));
        self.input_busses = busses_from_value(io.get("inputBusses"));
        self.output_busses = busses_from_value(io.get("outputBusses"));
        st("masterOutputBus", &mut self.master_output_bus);
        st("metronomeOutputBus", &mut self.metronome_output_bus);
        self.device_prefs.clear();
        for dv in io.get("devicePrefs").as_array().unwrap_or(&[]) {
            let name = dv.get("device").to_text();
            if name.is_empty() {
                continue;
            }
            self.device_prefs.insert(
                name,
                DevicePrefs {
                    buffer_size: dv.get("bufferSize").to_int(),
                    input_latency_offset: dv.get("inputLatencyOffset").to_int(),
                    output_latency_offset: dv.get("outputLatencyOffset").to_int(),
                },
            );
        }
        self.others = obj
            .iter()
            .filter(|(k, _)| !KNOWN.contains(k))
            .map(|(k, v)| (k.to_string(), v.clone()))
            .collect();
        true
    }

    /// From a file (`settings.json`, or one the user imports); false when it is missing or not
    /// settings JSON.
    pub fn load_from(&mut self, file: &Path) -> bool {
        std::fs::read_to_string(file)
            .ok()
            .and_then(|t| json::parse(&t).ok())
            .is_some_and(|v| v.is_object() && self.from_value(&v))
    }

    /// `change` applied to `file` as it is there NOW, and written: a key another program (the C++
    /// app) wrote meanwhile is kept. A file that is there but cannot be read is left alone, since
    /// writing the defaults over it would lose every setting in it.
    pub fn update_file(file: &Path, change: impl FnOnce(&mut Self)) -> std::io::Result<()> {
        let mut on_disk = Self::default();
        if !on_disk.load_from(file) && file.exists() {
            return Err(std::io::Error::new(
                std::io::ErrorKind::InvalidData,
                format!("{} cannot be read", file.display()),
            ));
        }
        change(&mut on_disk);
        on_disk.save_to(file)
    }

    /// The keys the Audio Settings window edits, taken from `from`: the devices and their
    /// preferences, the format for new projects, the MIDI ports switched off, the channel names
    /// and the busses with the master's and the click's. The legacy buffer sizes and the keys this
    /// version does not know stay as they are.
    pub fn take_device_keys(&mut self, from: &AudioSettings) {
        self.device_type = from.device_type.clone();
        self.input_device = from.input_device.clone();
        self.output_device = from.output_device.clone();
        self.sample_rate = from.sample_rate;
        self.record_bit_depth = from.record_bit_depth;
        self.device_prefs = from.device_prefs.clone();
        self.input_channel_names = from.input_channel_names.clone();
        self.output_channel_names = from.output_channel_names.clone();
        self.disabled_midi_inputs = from.disabled_midi_inputs.clone();
        self.disabled_midi_outputs = from.disabled_midi_outputs.clone();
        self.extra_input_devices = from.extra_input_devices.clone();
        self.extra_output_devices = from.extra_output_devices.clone();
        self.input_busses = from.input_busses.clone();
        self.output_busses = from.output_busses.clone();
        self.master_output_bus = from.master_output_bus.clone();
        self.metronome_output_bus = from.metronome_output_bus.clone();
        self.render_threads = from.render_threads;
        self.anticipation_ms = from.anticipation_ms;
    }

    pub fn save_to(&self, file: &Path) -> std::io::Result<()> {
        if let Some(d) = file.parent() {
            std::fs::create_dir_all(d)?;
        }
        std::fs::write(file, json::to_string(&self.to_value(), Spacing::Pretty))
    }
}
