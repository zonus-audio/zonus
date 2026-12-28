//! The Audio Settings window (lane I, P6 step 9; C++ `MainComponent::openAudioSettings`): File >
//! Audio Settings... opens it once; its Devices and Channels & Busses tabs report what the user did
//! and this carries it out -- the settings stored over `settings.json` as it is now (never in a
//! test: no settings folder), the satellites and the MIDI ports opened, the master re-routed.
//!
//! The main device, its buffer size and the project's rate move the running engine (lane A2's
//! reopen), as C++ `applyDeviceSetup` did.

use std::path::PathBuf;
use std::sync::Arc;

use zonus_app_core::audio_device_table::DeviceSelection;
use zonus_app_core::audio_devices_page::{
    DeviceChange, DeviceScan, DevicesPage, OpenDevice, bit_depth_choices, lookahead_at,
    lookahead_choices, render_thread_choices, render_threads_at, sample_rate_choices,
};
use zonus_app_core::audio_routing::{
    bus_bindings, effective_master_output_bus, metronome_output_channels,
};
use zonus_app_core::audio_settings::{AudioSettings, SETTINGS_FILE};
use zonus_app_core::channel_busses_page::{
    BusEdit, ChannelBussesPage, ChannelLayout, DeviceChannels, bus_chosen, master_bus_choices,
    metronome_bus_choices,
};
use zonus_app_core::commands::{self, CommandId};
use zonus_app_ui::audio_devices_view::{DevicesAction, DevicesShown};
use zonus_app_ui::audio_settings_view::{self as view, AudioSettingsAction, AudioSettingsView};
use zonus_app_ui::channel_busses_view::{BussesAction, BussesShown, SideShown};
use zonus_engine::live_midi::{CONTROL_SURFACE, VIRTUAL_KEYBOARD};
use zonus_io_api::{AudioBackend, BufferSizes, DeviceId, DeviceInfo, MidiBackend, MidiDirection};
use zonus_ui::{Action, Size, WindowKey};
use zonus_ui_winit::{FileDialog, WindowSpec};

use super::{Host, ZonusApp};

/// The audio and MIDI backends the window scans and opens on: the system's, or a test's fakes.
pub(crate) struct Io {
    pub audio: Vec<Arc<dyn AudioBackend>>,
    pub midi: Option<Arc<dyn MidiBackend>>,
}

/// A backend's name as the driver combo and `settings.json`'s `deviceType` say it.
pub(crate) fn driver_name(b: &dyn AudioBackend) -> String {
    match b.kind() {
        zonus_io_api::BackendKind::WasapiExclusive => "Wasapi exclusive".into(),
        zonus_io_api::BackendKind::Asio => zonus_app_ui::asio_logo::DRIVER.into(),
        kind => format!("{kind:?}"),
    }
}

/// The backend the settings' driver names, else the first with an output device, else the first
/// (C++ `setCurrentAudioDeviceType`). The middle step keeps a machine without an ASIO driver on
/// WASAPI, where ASIO is listed first.
pub(crate) fn backend_for(
    backends: &[Arc<dyn AudioBackend>],
    driver: &str,
) -> Option<Arc<dyn AudioBackend>> {
    let has_output = |b: &&Arc<dyn AudioBackend>| {
        b.devices()
            .is_ok_and(|d| d.iter().any(|d| !d.outputs.is_empty()))
    };
    (backends.iter())
        .find(|b| driver_name(b.as_ref()) == driver)
        .or_else(|| backends.iter().find(has_output))
        .or(backends.first())
        .cloned()
}

impl Io {
    pub fn system() -> Self {
        Self {
            audio: zonus_audio_io::backends()
                .into_iter()
                .map(Arc::from)
                .collect(),
            midi: zonus_midi_io::backends().into_iter().next().map(Arc::from),
        }
    }
}

#[derive(Default)]
pub(crate) struct AudioSettingsState {
    window: Option<(WindowKey, AudioSettingsView)>,
    pub(crate) devices: DevicesPage,
    busses: ChannelBussesPage,
    /// What the last change could not do, for the status.
    error: String,
    /// What the last Import or Export did, said in place of the device line until the next change
    /// (C++ `DevicesTableComponent::status`); an error wins over it.
    notice: String,
    /// None until first asked: the system's.
    pub io: Option<Io>,
}

impl ZonusApp {
    /// What the Devices tab's status says now.
    #[cfg(test)]
    pub(crate) fn audio_ui_status(&self) -> String {
        self.devices_shown().status
    }
}

impl AudioSettingsState {
    pub(crate) fn window(&self) -> Option<WindowKey> {
        self.window.as_ref().map(|(w, _)| *w)
    }
}

fn buffer_list(sizes: &BufferSizes) -> Vec<i32> {
    match sizes {
        BufferSizes::List(l) => l.iter().map(|b| *b as i32).collect(),
        // Every power of two in the range, as a person picks a buffer, after the smallest the
        // device takes when that is none: WASAPI exclusive's 144 frames (3 ms at 48 kHz) on a
        // Realtek, the lowest latency there is, was not on the list.
        BufferSizes::Range { min, max } => (!min.is_power_of_two())
            .then_some(*min)
            .into_iter()
            .chain((5..=13).map(|p| 1u32 << p))
            .filter(|b| b >= min && b <= max)
            .map(|b| b as i32)
            .collect(),
    }
}

fn channel_names(prefix: &str, channels: &[zonus_io_api::ChannelInfo]) -> Vec<String> {
    channels
        .iter()
        .enumerate()
        .map(|(i, c)| {
            c.name
                .clone()
                .unwrap_or_else(|| format!("{prefix} {}", i + 1))
        })
        .collect()
}

impl ZonusApp {
    fn io(&mut self) -> &Io {
        self.settings_ui.audio.io.get_or_insert_with(Io::system)
    }

    /// The backend of the driver the settings name.
    fn backend(&mut self) -> Option<Arc<dyn AudioBackend>> {
        let driver = self.audio_settings.device_type.clone();
        backend_for(&self.io().audio, &driver)
    }

    fn devices_now(&mut self) -> Vec<DeviceInfo> {
        self.backend()
            .and_then(|b| b.devices().ok())
            .unwrap_or_default()
    }

    fn scan(&mut self) -> DeviceScan {
        let devices = self.devices_now();
        let driver = self.backend().map(|b| driver_name(b.as_ref()));
        let io = self.io();
        let drivers: Vec<String> = io.audio.iter().map(|b| driver_name(b.as_ref())).collect();
        let ports = io
            .midi
            .as_ref()
            .and_then(|m| m.ports().ok())
            .unwrap_or_default();
        let midi = |d: MidiDirection| {
            ports
                .iter()
                .filter(|p| p.direction == d && !p.is_virtual)
                .map(|p| p.name.clone())
                .collect()
        };
        DeviceScan {
            driver: driver.unwrap_or_default(),
            drivers,
            inputs: devices
                .iter()
                .filter(|d| !d.inputs.is_empty())
                .map(|d| d.name.clone())
                .collect(),
            outputs: devices
                .iter()
                .filter(|d| !d.outputs.is_empty())
                .map(|d| d.name.clone())
                .collect(),
            midi_inputs: midi(MidiDirection::Input),
            midi_outputs: midi(MidiDirection::Output),
        }
    }

    fn open_device(&self) -> Option<OpenDevice> {
        let (d, c) = (self.audio.device.as_ref()?, self.audio.config.as_ref()?);
        Some(OpenDevice {
            name: d.name.clone(),
            sample_rate: f64::from(c.sample_rate),
            buffer: c.max_frames as i32,
            buffer_sizes: buffer_list(&d.buffer_sizes),
            sample_rates: d.sample_rates.iter().map(|r| f64::from(*r)).collect(),
            input_latency: c.latency.input_frames as i32,
            output_latency: c.latency.output_frames as i32,
        })
    }

    /// The channels open now: the main device's, then the satellites'.
    fn channel_layout(&mut self) -> ChannelLayout {
        // A satellite's channels named by its own driver, as the main device's are (io-config
        // Phase 3's deferral: they fell back to "In N").
        let infos = self.devices_now();
        let mut layout = ChannelLayout::default();
        if let Some(d) = &self.audio.device {
            layout.inputs.push(DeviceChannels {
                device: d.name.clone(),
                names: channel_names("Input", &d.inputs),
            });
            layout.outputs.push(DeviceChannels {
                device: d.name.clone(),
                names: channel_names("Output", &d.outputs),
            });
        }
        let h = &self.audio.handle;
        for (list, sats, output) in [
            (
                &mut layout.inputs,
                h.satellite_inputs().collect::<Vec<_>>(),
                false,
            ),
            (
                &mut layout.outputs,
                h.satellite_outputs().collect::<Vec<_>>(),
                true,
            ),
        ] {
            for s in sats {
                let info = infos.iter().find(|d| d.id == s.device);
                let mut names = info.map_or_else(Vec::new, |d| {
                    if output {
                        channel_names("Output", &d.outputs)
                    } else {
                        channel_names("Input", &d.inputs)
                    }
                });
                names.resize(s.channels, String::new());
                list.push(DeviceChannels {
                    device: s.name.clone(),
                    names,
                });
            }
        }
        layout
    }

    fn devices_shown(&self) -> DevicesShown {
        let open = self.open_device();
        let s = &self.audio_settings;
        let page = &self.settings_ui.audio.devices;
        let index = |list: &[String], name: &str| list.iter().position(|n| n == name).unwrap_or(0);
        DevicesShown {
            drivers: (
                page.scan.drivers.clone(),
                index(&page.scan.drivers, &page.scan.driver),
            ),
            rows: page.view(s, open.as_ref()),
            sample_rates: sample_rate_choices(open.as_ref(), self.session.project.sample_rate()),
            bit_depths: bit_depth_choices(self.session.project.record_bit_depth()),
            render_threads: render_thread_choices(
                s.render_threads,
                crate::audio::auto_render_threads(),
                std::thread::available_parallelism().map_or(1, std::num::NonZero::get),
            ),
            lookahead: lookahead_choices(s.anticipation_ms),
            status: self.status_text(open.as_ref()),
            can_measure: page.can_measure(),
        }
    }

    /// The Devices tab's status: the error, else what Import or Export said, else the open device.
    fn status_text(&self, open: Option<&OpenDevice>) -> String {
        let ui = &self.settings_ui.audio;
        if ui.error.is_empty() && !ui.notice.is_empty() {
            return ui.notice.clone();
        }
        ui.devices.status(open, &self.audio_settings, &ui.error)
    }

    fn busses_shown(&self) -> BussesShown {
        let s = &self.audio_settings;
        let p = &self.settings_ui.audio.busses;
        let side = |output| SideShown {
            channels: p.channel_rows(s, output),
            busses: p.bus_rows(s, output),
            pickers: p.picker_names(s, output),
        };
        BussesShown {
            input: side(false),
            output: side(true),
            master: master_bus_choices(s, &effective_master_output_bus(&self.session.project, s)),
            metronome: metronome_bus_choices(s),
        }
    }

    /// Both tabs again from the settings and what runs.
    pub(crate) fn show_audio_settings(&mut self, ui: &mut zonus_ui::Ui) {
        let (devices, busses) = (self.devices_shown(), self.busses_shown());
        if let Some((_, v)) = &mut self.settings_ui.audio.window {
            v.devices.show(ui, &devices);
            v.busses.show(ui, &busses);
        }
    }

    /// File > Audio Settings...: the window, opened once, on a fresh scan.
    pub(crate) fn audio_settings_command(&mut self, host: &mut dyn Host, id: CommandId) -> bool {
        if id != commands::AUDIO_SETTINGS {
            return false;
        }
        if self.settings_ui.audio.window.is_some() {
            return true;
        }
        // Settings that name no device show the one running (C++ stored what the engine opened at
        // start); nothing is written until something is changed.
        if let Some(d) = &self.audio.device {
            let s = &mut self.audio_settings;
            if s.output_device.is_empty() {
                s.output_device = d.name.clone();
            }
            if s.input_device.is_empty() && !d.inputs.is_empty() {
                s.input_device = d.name.clone();
            }
        }
        let scan = self.scan();
        self.settings_ui.audio.devices = DevicesPage::new(scan, &self.audio_settings);
        self.settings_ui.audio.busses = ChannelBussesPage::new(self.channel_layout());
        self.settings_ui.audio.error.clear();
        self.settings_ui.audio.notice.clear();
        // The defaults a machine with no busses gets, stored once, as C++ seeded them on opening.
        if self
            .settings_ui
            .audio
            .busses
            .seed_default_busses(&mut self.audio_settings)
            != [false; 2]
        {
            self.store_audio_settings();
            self.reroute();
        }
        let (w, h) = view::SIZE;
        let spec = WindowSpec::new(view::TITLE, Size::new(w, h));
        let (devices, busses) = (self.devices_shown(), self.busses_shown());
        if let Some(win) = host.open_window(spec)
            && let Some(root) = host.ui().root(win)
        {
            match AudioSettingsView::build(host.ui(), root, &devices, &busses) {
                Some(v) => self.settings_ui.audio.window = Some((win, v)),
                None => host.close_window(win),
            }
        }
        true
    }

    pub(crate) fn audio_settings_close(&mut self, host: &mut dyn Host, window: WindowKey) -> bool {
        if self.settings_ui.audio.window() != Some(window) {
            return false;
        }
        let logo = (self.settings_ui.audio.window.take()).and_then(|(_, v)| v.devices.logo);
        host.close_window(window);
        if let Some(logo) = logo {
            host.ui().remove_image(logo);
        }
        true
    }

    /// An action from the Audio Settings window; false for anyone else's.
    pub(crate) fn audio_settings_action(&mut self, host: &mut dyn Host, action: &Action) -> bool {
        let Some((win, v)) = &self.settings_ui.audio.window else {
            return false;
        };
        if host.ui().window_of(action.source) != Some(*win) {
            return false;
        }
        let (win, a) = (*win, v.on_action(action));
        match a {
            Some(AudioSettingsAction::Devices(d)) => self.devices_action(host, win, d),
            Some(AudioSettingsAction::Busses(b)) => self.busses_action(b),
            None => return true,
        }
        self.show_audio_settings(host.ui());
        true
    }

    pub(crate) fn devices_action(&mut self, host: &mut dyn Host, win: WindowKey, a: DevicesAction) {
        let open = self.open_device();
        let project_rate = self.session.project.sample_rate();
        self.settings_ui.audio.error.clear();
        self.settings_ui.audio.notice.clear();
        let s = &mut self.audio_settings;
        let page = &mut self.settings_ui.audio.devices;
        let change = match a {
            DevicesAction::Click(row, column) => page.click(row, column, s),
            DevicesAction::Buffer(row, index) => {
                let size = page
                    .buffer_sizes(row, s, open.as_ref())
                    .and_then(|(sizes, _)| sizes.get(index).copied());
                match size {
                    Some(size) => page.buffer_chosen(row, size, s),
                    None => DeviceChange::None,
                }
            }
            DevicesAction::Latency(row, input, samples) => {
                page.latency_typed(row, input, samples, s)
            }
            DevicesAction::RenderThreads(i) => {
                s.render_threads = render_threads_at(i);
                if let Err(e) = self.audio.set_render_threads(s.render_threads) {
                    eprintln!("zonus: the audio threads were not changed: {e}");
                }
                DeviceChange::Save
            }
            DevicesAction::Lookahead(i) => {
                s.anticipation_ms = lookahead_at(i);
                if let Err(e) = self.audio.set_anticipation(s.anticipation_ms) {
                    eprintln!("zonus: rendering ahead was not changed: {e}");
                }
                // The rings are the build's.
                if let Err(e) = self.adopt_engine() {
                    eprintln!("zonus: {e}");
                }
                DeviceChange::Save
            }
            DevicesAction::BitDepth(i) => {
                let bits = bit_depth_choices(0).0[i].parse().unwrap_or(24);
                s.record_bit_depth = bits;
                self.session.project.set_record_bit_depth(bits);
                DeviceChange::Save
            }
            DevicesAction::SampleRate(i) => {
                // The project's rate, and the device opened at it (C++ `setSampleRate` + `apply`).
                let (rates, _) = sample_rate_choices(open.as_ref(), project_rate);
                match rates.get(i).and_then(|r| r.parse::<f64>().ok()) {
                    Some(rate) => {
                        self.session.project.set_sample_rate(rate);
                        s.sample_rate = rate;
                        page.apply(s)
                    }
                    None => DeviceChange::None,
                }
            }
            DevicesAction::Driver(i) => match page.scan.drivers.get(i).cloned() {
                Some(d) if d != page.scan.driver => {
                    self.driver_chosen(d);
                    return;
                }
                _ => DeviceChange::None,
            },
            DevicesAction::Export => {
                self.export_audio_settings(host, win);
                DeviceChange::None
            }
            DevicesAction::Import => {
                self.import_audio_settings(host, win);
                DeviceChange::None
            }
            DevicesAction::MeasureLatency => {
                self.open_latency(host);
                DeviceChange::None
            }
        };
        self.carry_out(change);
    }

    /// What a change on the Devices tab asks for, done.
    /// Another driver (C++ `onDriverChanged`): it names its devices differently, so its default
    /// devices are adopted and the satellites dropped; the engine moves to its output.
    fn driver_chosen(&mut self, driver: String) {
        self.audio_settings.device_type = driver;
        let devices = self.devices_now();
        let pick = |default: fn(&DeviceInfo) -> bool, has: fn(&DeviceInfo) -> bool| {
            (devices.iter().find(|d| default(d) && has(d)))
                .or(devices.iter().find(|d| has(d)))
                .map(|d| d.name.clone())
                .unwrap_or_default()
        };
        let s = &mut self.audio_settings;
        s.output_device = pick(|d| d.is_default_output, |d| !d.outputs.is_empty());
        s.input_device = pick(|d| d.is_default_input, |d| !d.inputs.is_empty());
        s.extra_input_devices.clear();
        s.extra_output_devices.clear();
        let scan = self.scan();
        self.settings_ui.audio.devices = DevicesPage::new(scan, &self.audio_settings);
        let s = &self.audio_settings;
        let sel = DeviceSelection {
            input_device: s.input_device.clone(),
            output_device: s.output_device.clone(),
            extra_input_devices: Vec::new(),
            extra_output_devices: Vec::new(),
        };
        self.carry_out(DeviceChange::Audio(sel));
    }

    fn carry_out(&mut self, change: DeviceChange) {
        match change {
            DeviceChange::None => return,
            DeviceChange::Save => {}
            DeviceChange::Audio(sel) => {
                self.settings_ui.audio.error.clear();
                // The main device first (its rate and block are the satellites'), then the
                // satellites, as C++ ordered them.
                self.open_main(&sel.output_device);
                self.open_satellites();
            }
            DeviceChange::Midi { inputs, outputs } => self.open_midi_ports(&inputs, &outputs),
        }
        self.store_audio_settings();
        self.reroute();
    }

    /// At start (C++ opened them with the device): the satellites the settings name and the MIDI
    /// ports they leave on, of those plugged in now.
    pub(crate) fn open_devices_from_settings(&mut self) {
        self.open_satellites();
        let scan = self.scan();
        let ports = DevicesPage::new(scan, &self.audio_settings).midi_ports(&self.audio_settings);
        if let DeviceChange::Midi { inputs, outputs } = ports {
            self.open_midi_ports(&inputs, &outputs);
        }
        // The sources the app feeds itself exist from the start, as in C++: a track's MIDI input
        // menu lists the sources that EXIST, and routing a track to one comes before the first key
        // or knob that would have created it.
        for name in [VIRTUAL_KEYBOARD, CONTROL_SURFACE] {
            if let Err(e) = self.audio.handle.virtual_midi_source(name) {
                eprintln!("zonus: {e}");
            }
        }
        self.reroute();
        if !self.settings_ui.audio.error.is_empty() {
            eprintln!("zonus: {}", self.settings_ui.audio.error);
        }
    }

    /// The engine moved to `name` at the project's rate (when the device offers it) and the buffer
    /// size stored for it, when that is not what runs. A device that will not open says why, and the one before keeps playing.
    fn open_main(&mut self, name: &str) {
        let Some(device) = self.devices_now().into_iter().find(|d| d.name == name) else {
            return;
        };
        let stored = self.audio_settings.buffer_size_for(name);
        let buffer = u32::try_from(stored).ok().filter(|b| *b > 0);
        let wanted = self.session.project.sample_rate().round() as u32;
        let (rate, warning) =
            zonus_app_core::audio_settings::device_rate_for(&device.sample_rates, wanted)
                .map_or((None, None), |(r, w)| (Some(r), w));
        // By id: WASAPI's shared and exclusive drivers name one endpoint alike, and the exclusive
        // one was taken for the shared one running and never opened.
        let running = self
            .audio
            .device
            .as_ref()
            .is_some_and(|d| d.id == device.id);
        let config = self.audio.config.as_ref();
        let same_block = buffer.is_none() || buffer == config.map(|c| c.max_frames);
        let same_rate = rate.is_none() || rate == config.map(|c| c.sample_rate);
        if running && same_block && same_rate {
            return;
        }
        let Some(backend) = self.backend() else {
            return;
        };
        // The running device's own driver, to fall back to: another one does not know it.
        let running_on = self.audio.device.as_ref().map(|d| d.backend);
        let previous = (self.io().audio.iter())
            .find(|b| Some(b.kind()) == running_on)
            .unwrap_or(&backend)
            .clone();
        // The project is rebuilt for the new rate and block after the satellites (`reroute`).
        let (new, previous) = (backend.as_ref(), previous.as_ref());
        match self.audio.reopen(new, previous, device, buffer, rate) {
            Err(e) => self.settings_ui.audio.error = e,
            Ok(_) if warning.is_some() => self.pending_status = warning,
            Ok(_) => {}
        }
    }

    /// The satellites the settings name, opened on the running engine (and the rest closed).
    pub(crate) fn open_satellites(&mut self) {
        let devices = self.devices_now();
        let s = &self.audio_settings;
        let ids = |names: &[String]| -> Vec<(DeviceId, u32)> {
            names
                .iter()
                .filter_map(|n| devices.iter().find(|d| &d.name == n))
                .map(|d| (d.id.clone(), s.buffer_size_for(&d.name).max(0) as u32))
                .collect()
        };
        // The engine runs on the main OUTPUT with all its inputs; an input chosen on another
        // device is bridged as a satellite, as every other enabled input is -- only while a track
        // wants input (C++ `reopenInputPool`): on macOS the first open is the microphone prompt.
        let mut inputs = s.extra_input_devices.clone();
        if !s.input_device.is_empty()
            && s.input_device != s.output_device
            && !inputs.contains(&s.input_device)
        {
            inputs.insert(0, s.input_device.clone());
        }
        self.inputs_wanted = self.session.project.any_track_wants_input();
        if !self.inputs_wanted {
            inputs.clear();
        }
        let (ins, outs) = (ids(&inputs), ids(&s.extra_output_devices));
        let Some(backend) = self.backend() else {
            return;
        };
        let mut errors = Vec::new();
        match self
            .audio
            .handle
            .open_satellite_inputs(backend.as_ref(), &ins)
        {
            Ok(e) => errors.extend(e),
            Err(e) => errors.push(e),
        }
        match self
            .audio
            .handle
            .open_satellite_outputs(backend.as_ref(), &outs)
        {
            Ok(e) => errors.extend(e),
            Err(e) => errors.push(e),
        }
        if !errors.is_empty() {
            self.settings_ui.audio.error = errors.join("; ");
        }
    }

    /// Exactly these MIDI ports open.
    pub(crate) fn open_midi_ports(&mut self, inputs: &[String], outputs: &[String]) {
        let Some(midi) = self.io().midi.clone() else {
            return;
        };
        let mut errors = self.audio.handle.open_midi_inputs(midi.as_ref(), inputs);
        if let Err(e) = self.audio.handle.open_midi_outputs(midi, outputs) {
            errors.push(e);
        }
        if !errors.is_empty() {
            self.settings_ui.audio.error = errors.join("; ");
        }
        // Sources came or went: a mapping's device resolves to another slot, or to none.
        self.publish_surface_claims();
        self.publish_midi_outputs();
    }

    /// The MIDI outputs open now told to the project: a track's output named for a port that is
    /// not among them has no destination (C++ `getMidiOutputIndex() < 0`). The lanes show it.
    pub(crate) fn publish_midi_outputs(&mut self) {
        let open = self.audio.handle.open_midi_output_names();
        self.session.project.set_open_midi_outputs(open);
    }

    /// The devices open now told to the settings (a bus on an absent device is unbound), the bound
    /// busses given to the project and the click to its bus (C++ `republishDevicesAndReresolve`);
    /// the project is rebuilt after it by `adopt_engine`, which calls this first.
    pub(crate) fn publish_bus_routing(&mut self) {
        let h = &self.audio.handle;
        let mut open: Vec<String> = self.audio.device.iter().map(|d| d.name.clone()).collect();
        open.extend(h.satellite_inputs().map(|s| s.name.clone()));
        open.extend(h.satellite_outputs().map(|s| s.name.clone()));
        let s = &mut self.audio_settings;
        s.available_devices = open;
        self.session.project.set_bus_bindings(bus_bindings(s));
        let (l, r) = metronome_output_channels(s);
        self.audio.handle.live().set_click_outputs(l, r);
        self.publish_midi_outputs();
    }

    /// After a change of devices or busses: the routing published and the project rebuilt on it,
    /// the master routed to its bus.
    fn reroute(&mut self) {
        if let Err(e) = self.adopt_engine() {
            self.settings_ui.audio.error = e;
        }
    }

    fn settings_file(&self) -> Option<PathBuf> {
        self.model.dir.as_ref().map(|d| d.join(SETTINGS_FILE))
    }

    /// The window's keys written over `settings.json` as it is now.
    pub(crate) fn store_audio_settings(&mut self) {
        let Some(file) = self.settings_file() else {
            return;
        };
        let mine = self.audio_settings.clone();
        if let Err(e) = AudioSettings::update_file(&file, |d| d.take_device_keys(&mine)) {
            self.settings_ui.audio.error = format!("The settings were not saved: {e}");
        }
    }

    fn busses_action(&mut self, a: BussesAction) {
        self.settings_ui.audio.error.clear();
        self.settings_ui.audio.notice.clear();
        let s = &mut self.audio_settings;
        let page = &self.settings_ui.audio.busses;
        let (output, edit) = match a {
            BussesAction::RenameChannel {
                output,
                channel,
                name,
            } => (output, BusEdit::RenameChannel(channel, name)),
            BussesAction::RenameBus { output, bus, name } => {
                (output, BusEdit::RenameBus(bus, name))
            }
            BussesAction::Pick {
                output,
                bus,
                k,
                item,
            } => (
                output,
                BusEdit::PickChannel {
                    bus,
                    k,
                    channel: item,
                },
            ),
            BussesAction::Width { output, bus, width } => (output, BusEdit::SetWidth(bus, width)),
            BussesAction::Remove { output, bus } => (output, BusEdit::Remove(bus)),
            BussesAction::AddMono(o) => (o, BusEdit::AddMono),
            BussesAction::AddStereo(o) => (o, BusEdit::AddStereo),
            // Eight wide, C++'s prompt's first answer; the width is then typed on the bus's row.
            BussesAction::AddMultichannel(o) => (o, BusEdit::AddMultichannel(8)),
            BussesAction::Master(i) => {
                // The project's choice (it owns it, so an undo takes it back), and this machine's
                // default for a project that has made none.
                let bus = bus_chosen(s, i);
                self.session.project.set_master_output_bus_name(&bus);
                s.master_output_bus = bus;
                self.store_audio_settings();
                self.reroute();
                return;
            }
            BussesAction::Metronome(i) => {
                s.metronome_output_bus = bus_chosen(s, i);
                self.store_audio_settings();
                self.reroute();
                return;
            }
        };
        let outcome = page.edit(s, output, edit);
        if let Some((old, new)) = outcome.output_renamed
            && self.session.project.master_output_bus_name() == old
        {
            self.session.project.follow_master_output_bus_rename(&new);
        }
        self.store_audio_settings();
        self.reroute();
    }

    fn export_audio_settings(&mut self, host: &mut dyn Host, win: WindowKey) {
        let dialog = FileDialog::new()
            .title("Export audio settings")
            .file_name("zonus-audio-settings.json")
            .filter("Settings", &["json"]);
        let Some(path) = host.save_file(win, &dialog) else {
            return;
        };
        let path = path.with_extension("json");
        let name = path
            .file_name()
            .map_or_else(String::new, |n| n.to_string_lossy().into_owned());
        let mut exported = self.audio_settings.clone();
        exported.agent_endpoint_enabled = false;
        match exported.save_to(&path) {
            Ok(()) => self.settings_ui.audio.notice = format!("Exported audio settings to {name}"),
            Err(e) => {
                self.settings_ui.audio.error = format!("Export failed: {}: {e}", path.display());
            }
        }
    }

    /// Settings from a file adopted as this machine's and applied (C++
    /// `DevicesTableComponent::importSettings`): the project takes the rate and bit depth, the
    /// devices are opened by the paths a pick by hand takes (`carry_out`: the main first, then the
    /// satellites), the open project's busses stay visible, the busses resolve again on what is
    /// open (`reroute`), the page is rescanned and says what happened.
    fn import_audio_settings(&mut self, host: &mut dyn Host, win: WindowKey) {
        let dialog = FileDialog::new()
            .title("Import audio settings")
            .filter("Settings", &["json"]);
        let Some(path) = host.pick_files(win, &dialog).into_iter().next() else {
            return;
        };
        let file = path
            .file_name()
            .map_or_else(String::new, |n| n.to_string_lossy().into_owned());
        let mut loaded = self.audio_settings.clone();
        if !loaded.load_from(&path) {
            self.settings_ui.audio.error =
                format!("Import failed (not valid settings JSON): {file}");
            return;
        }
        loaded.agent_endpoint_enabled = self.audio_settings.agent_endpoint_enabled;
        self.audio_settings = loaded;
        // The format first: the main device opens at the project's rate.
        let s = &self.audio_settings;
        let project = &mut self.session.project;
        project.set_sample_rate(s.sample_rate);
        project.set_record_bit_depth(s.record_bit_depth);
        zonus_app_core::audio_routing::merge_project_busses_into_settings(
            &self.session.project,
            &mut self.audio_settings,
        );
        // A rescan, so an imported driver's devices are listed.
        let scan = self.scan();
        self.settings_ui.audio.devices = DevicesPage::new(scan, &self.audio_settings);
        let s = &self.audio_settings;
        let sel = DeviceSelection {
            input_device: s.input_device.clone(),
            output_device: s.output_device.clone(),
            extra_input_devices: s.extra_input_devices.clone(),
            extra_output_devices: s.extra_output_devices.clone(),
        };
        let missing = (!sel.output_device.is_empty()
            && !self
                .settings_ui
                .audio
                .devices
                .scan
                .outputs
                .contains(&sel.output_device))
        .then(|| sel.output_device.clone());
        self.carry_out(DeviceChange::Audio(sel));
        let ports = self
            .settings_ui
            .audio
            .devices
            .midi_ports(&self.audio_settings);
        self.carry_out(ports);
        self.settings_ui.audio.notice = match missing {
            Some(name) => format!(
                "Imported audio settings from {file}; \"{name}\" is not on this machine, so the \
                 running device stays"
            ),
            None => format!("Imported audio settings from {file}"),
        };
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_range_lists_its_powers_of_two_after_a_smallest_size_that_is_none() {
        let list = |min, max| buffer_list(&BufferSizes::Range { min, max });
        assert_eq!(list(144, 1024), vec![144, 256, 512, 1024]);
        assert_eq!(list(16, 128), vec![32, 64, 128]);
        assert_eq!(list(64, 256), vec![64, 128, 256]);
    }
}
