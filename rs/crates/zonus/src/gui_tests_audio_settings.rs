//! The Audio Settings window driven as the app is (lane I), on fake devices and MIDI ports: it
//! opens once, seeds the busses of a machine with none, switches a MIDI port off from its box,
//! adds a bus on the Channels & Busses tab and closes. No settings folder: nothing is written.
//! `ZONUS_SETTINGS_SNAPSHOT=<file.ppm>` also renders both tabs, for a look.

use std::sync::Arc;

use zonus_io_api::fake::FakeMidiBackend;
use zonus_io_api::{MidiDirection, MidiPortId, MidiPortInfo};

use super::*;
use crate::gui::audio_settings::Io;

fn port(name: &str, direction: MidiDirection) -> MidiPortInfo {
    MidiPortInfo {
        id: MidiPortId(name.into()),
        name: name.into(),
        direction,
        is_virtual: false,
    }
}

/// The app on a two-in, two-out interface, a keyboard and a synth plugged in.
fn fixture() -> Fixture {
    let mut f = Fixture::with_device(FakeDevice::interface("speakers", 2, 2));
    f.app.settings_ui.audio.io = Some(Io {
        audio: vec![Arc::new(f.backend.clone())],
        midi: Some(Arc::new(FakeMidiBackend::new(vec![
            port("Keys", MidiDirection::Input),
            port("Synth", MidiDirection::Output),
        ]))),
    });
    f
}

#[test]
fn audio_settings_open_once_switch_a_midi_port_off_and_add_a_bus() {
    let mut f = fixture();
    f.command(commands::AUDIO_SETTINGS);
    let win = f
        .app
        .settings_ui
        .audio
        .window()
        .expect("the Audio Settings window");
    f.command(commands::AUDIO_SETTINGS);
    assert_eq!(f.app.settings_ui.audio.window(), Some(win), "opened once");
    let titles: Vec<&str> = f.s.opened.iter().map(|s| s.title.as_str()).collect();
    println!("opened {titles:?}");
    assert_eq!(titles.iter().filter(|t| **t == "Audio Settings").count(), 1);

    // A machine with no busses gets a mono bus per channel and a pair per two.
    let names = |b: &[zonus_app_core::audio_settings::AudioBus]| -> Vec<String> {
        b.iter().map(|b| b.name.clone()).collect()
    };
    let s = &f.app.audio_settings;
    println!(
        "in {:?} out {:?}",
        names(&s.input_busses),
        names(&s.output_busses)
    );
    assert_eq!(names(&s.input_busses), ["In 1", "In 2", "In 1+2"]);
    assert_eq!(names(&s.output_busses), ["Out 1", "Out 2", "Out 1+2"]);

    f.h.set_window(win);
    f.h.frame();
    snapshot_window_into(&mut f, win, "ZONUS_SETTINGS_SNAPSHOT", "-audio-devices");
    // The boxes in table order: speakers In, Out, Main; Keys In; Synth Out. The running device
    // shows ticked, though the settings named none.
    let boxes = f.h.access().all(Role::CheckBox);
    let ticked: Vec<bool> = boxes
        .iter()
        .map(|b| b.node.toggled() == Some(zonus_ui::accesskit::Toggled::True))
        .collect();
    println!("ticked {ticked:?}");
    assert_eq!(ticked, [true, true, true, true, true]);
    println!("{} boxes", boxes.len());
    assert_eq!(boxes.len(), 5);
    let keys = boxes[3].centre();
    f.h.click(keys);
    f.deliver();
    println!("off: {:?}", f.app.audio_settings.disabled_midi_inputs);
    assert_eq!(f.app.audio_settings.disabled_midi_inputs, ["Keys"]);

    f.h.click_on(Role::Tab, Some("Channels & Busses"));
    f.deliver();
    snapshot_window_into(&mut f, win, "ZONUS_SETTINGS_SNAPSHOT", "-audio-busses");
    let add = f.h.access().all(Role::Button);
    let stereo = add
        .iter()
        .find(|n| n.node.label() == Some("+ Stereo bus"))
        .expect("+ Stereo bus")
        .centre();
    f.h.click(stereo);
    f.deliver();
    let s = &f.app.audio_settings;
    println!("in {:?}", names(&s.input_busses));
    assert_eq!(
        names(&s.input_busses).last().map(String::as_str),
        Some("Stereo 4")
    );
    // The project resolves it by name now: bound to the running device's first two inputs.
    let bound = f
        .app
        .session
        .project
        .bus_bindings()
        .input("Stereo 4")
        .map(<[i32]>::to_vec);
    println!("Stereo 4 -> {bound:?}");
    assert_eq!(bound, Some(vec![0, 1]));

    f.with(|a, h| a.close_requested(h, win));
    assert!(f.app.settings_ui.audio.window().is_none());
}

#[test]
fn main_on_another_device_moves_the_running_engine_there() {
    let mut f = fixture();
    let mut phones = FakeDevice::interface("phones", 0, 2);
    phones.info.default_buffer_frames = 128;
    let both = zonus_io_api::fake::FakeAudioBackend::new(vec![
        FakeDevice::interface("speakers", 2, 2),
        phones,
    ]);
    f.app.settings_ui.audio.io.as_mut().unwrap().audio = vec![Arc::new(both)];
    let transport = Arc::clone(f.app.audio.transport());
    f.command(commands::AUDIO_SETTINGS);
    let win = f.app.settings_ui.audio.window().unwrap();
    f.h.set_window(win);
    f.h.frame();
    // speakers In, Out, Main; phones Out, Main; Keys In; Synth Out.
    let boxes = f.h.access().all(Role::CheckBox);
    assert_eq!(boxes.len(), 7);
    f.h.click(boxes[4].centre());
    f.deliver();
    let now = f.app.audio.describe();
    println!("{now:?}; status {:?}", f.app.audio_ui_status());
    assert_eq!(
        f.app.audio.device.as_ref().map(|d| d.name.as_str()),
        Some("phones")
    );
    assert_eq!(f.app.audio.config.as_ref().map(|c| c.max_frames), Some(128));
    assert!(
        Arc::ptr_eq(&transport, f.app.audio.transport()),
        "the same engine"
    );
    assert_eq!(f.app.audio_settings.output_device, "phones");
    assert_eq!(
        f.app.audio_settings.extra_output_devices,
        ["speakers"],
        "the old main plays on as a satellite"
    );
    // In and out, one satellite: opened once, as one duplex stream (lane A2's pool).
    assert!(
        !f.app.audio_ui_status().contains("Error"),
        "{}",
        f.app.audio_ui_status()
    );
}

/// The project's rate chosen: the project takes it and the device runs at it, the engine the same
/// (C++ `setSampleRate` then `apply`).
#[test]
fn the_project_rate_moves_the_device_to_it() {
    use zonus_app_ui::audio_devices_view::DevicesAction;
    let mut f = fixture();
    let transport = Arc::clone(f.app.audio.transport());
    f.command(commands::AUDIO_SETTINGS);
    let win = f.app.settings_ui.audio.window().unwrap();
    // The fake device offers 44100, 48000 and 96000.
    f.with(|a, h| a.devices_action(h, win, DevicesAction::SampleRate(2)));
    let rate = f.app.audio.config.as_ref().map(|c| c.sample_rate);
    println!(
        "device {rate:?}, project {}, settings {}; status {:?}",
        f.app.session.project.sample_rate(),
        f.app.audio_settings.sample_rate,
        f.app.audio_ui_status()
    );
    assert_eq!(rate, Some(96_000));
    assert_eq!(f.app.session.project.sample_rate(), 96_000.0);
    assert_eq!(f.app.audio_settings.sample_rate, 96_000.0);
    assert!(
        Arc::ptr_eq(&transport, f.app.audio.transport()),
        "the same engine"
    );
}

/// Measure latency on a cable loopback (the fake device returns output 1 on input 1, 1500 frames
/// later): the window finds the round trip, and Apply puts it on the device's output offset, which
/// the Audio Settings table then shows.
#[test]
fn latency_is_measured_on_a_loopback_and_applied() {
    use zonus_io_api::fake::InputSignal;
    let device = FakeDevice::interface("speakers", 2, 2).with_input(InputSignal::Loopback {
        from_output: 0,
        to_input: 0,
        delay_frames: 1500,
    });
    let mut f = Fixture::with_device(device);
    f.app.settings_ui.audio.io = Some(Io {
        audio: vec![Arc::new(f.backend.clone())],
        midi: None,
    });
    f.command(commands::AUDIO_SETTINGS);
    let settings = f.app.settings_ui.audio.window().unwrap();
    f.h.set_window(settings);
    f.h.frame();
    f.h.click_on(Role::Button, Some("Measure latency..."));
    f.deliver();
    let win = f
        .app
        .settings_ui
        .latency
        .open
        .as_ref()
        .expect("the Measure Latency window")
        .window;
    f.h.set_window(win);
    f.h.frame();
    snapshot_window_into(&mut f, win, "ZONUS_SETTINGS_SNAPSHOT", "-latency-ready");
    f.h.click_on(Role::Button, Some("Measure"));
    f.deliver();
    let id = f.app.audio.device.as_ref().unwrap().id.clone();
    let mut asked = 0;
    while f
        .app
        .settings_ui
        .latency
        .open
        .as_ref()
        .unwrap()
        .dialog
        .measuring()
        && asked < 400
    {
        // One ask every 50 ms of audio, as the app asks: ten blocks of 256 at 48 kHz.
        f.backend.pump(&id, 10);
        let now = f.h.now();
        f.with(|a, h| a.poll_latency(h.ui(), now));
        asked += 1;
    }
    f.h.frame();
    let status = f
        .app
        .settings_ui
        .latency
        .open
        .as_ref()
        .unwrap()
        .dialog
        .status
        .clone();
    println!("after {asked} asks:\n{status}");
    assert!(status.starts_with("Round-trip: 15"), "{status}");
    snapshot_window_into(&mut f, win, "ZONUS_SETTINGS_SNAPSHOT", "-latency-measured");

    f.h.click_on(Role::Button, Some("Apply offset"));
    f.deliver();
    let offset = f.app.audio_settings.output_latency_offset_for("speakers");
    println!("output offset {offset}");
    assert!(
        (offset - 1500).abs() <= 2,
        "the round trip less the reported 0: {offset}"
    );
    f.with(|a, h| a.close_requested(h, win));
    assert!(f.app.settings_ui.latency.open.is_none());

    // A run left by closing its window is cancelled: the next one starts at once.
    f.h.set_window(settings);
    f.h.frame();
    f.h.click_on(Role::Button, Some("Measure latency..."));
    f.deliver();
    let win = f.app.settings_ui.latency.open.as_ref().unwrap().window;
    f.h.set_window(win);
    f.h.frame();
    f.h.click_on(Role::Button, Some("Measure"));
    f.deliver();
    assert!(f.app.audio.handle.is_calibrating());
    f.with(|a, h| a.close_requested(h, win));
    assert!(
        !f.app.audio.handle.is_calibrating(),
        "cancelled with its window"
    );
    assert!(f.app.audio.handle.start_latency_calibration(0, 0).is_ok());
}

/// A fake backend under another driver's name, so the combo has two to choose between.
struct As(
    zonus_io_api::BackendKind,
    zonus_io_api::fake::FakeAudioBackend,
);

impl zonus_io_api::AudioBackend for As {
    fn kind(&self) -> zonus_io_api::BackendKind {
        self.0
    }
    fn devices(&self) -> zonus_io_api::IoResult<Vec<zonus_io_api::DeviceInfo>> {
        self.1.devices()
    }
    fn open(
        &self,
        device: &zonus_io_api::DeviceId,
        config: &zonus_io_api::StreamConfig,
        callback: Box<dyn zonus_io_api::AudioCallback>,
    ) -> zonus_io_api::IoResult<Box<dyn zonus_io_api::AudioStream>> {
        self.1.open(device, config, callback)
    }
    fn set_event_handler(&self, handler: zonus_io_api::DeviceEventHandler) {
        self.1.set_event_handler(handler);
    }
}

/// C++ `onDriverChanged`: another driver chosen in the combo lists its own devices, adopts its
/// default output and drops the satellites, and the engine moves onto it.
#[test]
fn another_driver_lists_its_devices_and_the_engine_moves_to_its_output() {
    use zonus_app_ui::audio_devices_view::DevicesAction;
    use zonus_io_api::fake::{FakeAudioBackend, FakeDevice};
    let mut f = fixture();
    let jack = FakeAudioBackend::new(vec![FakeDevice::interface("system", 2, 2)]);
    if let Some(io) = &mut f.app.settings_ui.audio.io {
        io.audio
            .push(Arc::new(As(zonus_io_api::BackendKind::Jack, jack)));
    }
    f.app.audio_settings.extra_output_devices = vec!["elsewhere".into()];
    f.command(commands::AUDIO_SETTINGS);
    let win = f.app.settings_ui.audio.window().unwrap();
    let drivers = f.app.settings_ui.audio.devices.scan.drivers.clone();
    assert_eq!(drivers, ["Fake", "Jack"], "both drivers in the combo");
    f.with(|a, h| a.devices_action(h, win, DevicesAction::Driver(1)));
    let s = &f.app.audio_settings;
    assert_eq!(
        (s.device_type.as_str(), s.output_device.as_str()),
        ("Jack", "system"),
        "the driver and its device kept"
    );
    assert!(s.extra_output_devices.is_empty(), "the satellites dropped");
    assert_eq!(
        f.app.settings_ui.audio.devices.scan.driver, "Jack",
        "the page lists the new driver's devices"
    );
    assert_eq!(
        f.app.audio.device.as_ref().map(|d| d.name.as_str()),
        Some("system"),
        "the engine runs on it"
    );
}

/// Render ahead: 100 ms until chosen otherwise, a
/// choice the engine's at once and the settings' `anticipationMs`, Off stored as 0.
#[test]
fn the_lookahead_chosen_is_the_engines_and_stored() {
    use zonus_app_ui::audio_devices_view::DevicesAction;
    let mut f = fixture();
    assert_eq!(f.app.audio_settings.anticipation_ms, 100, "the default");
    f.command(commands::AUDIO_SETTINGS);
    let win = f.app.settings_ui.audio.window().unwrap();
    // Off, 50, 100, 200, 500 ms.
    f.with(|a, h| a.devices_action(h, win, DevicesAction::Lookahead(0)));
    assert_eq!(
        (
            f.app.audio_settings.anticipation_ms,
            f.app.audio.anticipation_ms()
        ),
        (0, 0),
        "(stored, the engine's): Off"
    );
    f.with(|a, h| a.devices_action(h, win, DevicesAction::Lookahead(3)));
    assert_eq!(
        (
            f.app.audio_settings.anticipation_ms,
            f.app.audio.anticipation_ms()
        ),
        (200, 200),
        "(stored, the engine's)"
    );
}

/// Audio threads: a count chosen is the engine's at once and the
/// settings' `renderThreads`; Auto is stored as 0 and gives the machine's own count; each worker
/// joins the stream's real-time context.
#[test]
fn the_audio_threads_chosen_are_the_engines_and_stored_auto_as_zero() {
    use zonus_app_ui::audio_devices_view::DevicesAction;
    let mut f = fixture();
    f.command(commands::AUDIO_SETTINGS);
    let win = f.app.settings_ui.audio.window().unwrap();
    // The list: Auto, then 1, 2, ...: index 3 is three threads.
    f.with(|a, h| a.devices_action(h, win, DevicesAction::RenderThreads(3)));
    assert_eq!(
        (
            f.app.audio_settings.render_threads,
            f.app.audio.render_threads()
        ),
        (3, 3),
        "(stored, the engine's)"
    );
    let started = std::time::Instant::now();
    while f.backend.realtime_threads().1 < 2 && started.elapsed().as_secs() < 5 {
        std::thread::yield_now();
    }
    assert_eq!(
        f.backend.realtime_threads().1,
        2,
        "the two workers are in the stream's real-time context"
    );
    f.with(|a, h| a.devices_action(h, win, DevicesAction::RenderThreads(0)));
    assert_eq!(
        f.app.audio_settings.render_threads, 0,
        "Auto is stored as 0"
    );
    assert_eq!(
        f.app.audio.render_threads(),
        crate::audio::auto_render_threads(),
        "and is the machine's count"
    );
}

/// Native PipeWire (zonus-io v0.7.0) as a driver of its own: chosen in the combo, its "Default"
/// device -- the system's default sink and source, named for good so a saved choice finds it again
/// -- is adopted and the engine runs on it; the driver is saved as "PipeWire".
#[test]
fn the_pipewire_driver_runs_the_engine_on_its_default_device() {
    use zonus_app_ui::audio_devices_view::DevicesAction;
    use zonus_io_api::fake::{FakeAudioBackend, FakeDevice};
    let mut f = fixture();
    let pipewire = FakeAudioBackend::new(vec![
        FakeDevice::interface("Default", 2, 2),
        FakeDevice::interface("Built-in Audio", 2, 2),
    ]);
    if let Some(io) = &mut f.app.settings_ui.audio.io {
        io.audio
            .push(Arc::new(As(zonus_io_api::BackendKind::PipeWire, pipewire)));
    }
    f.command(commands::AUDIO_SETTINGS);
    let win = f.app.settings_ui.audio.window().unwrap();
    let drivers = f.app.settings_ui.audio.devices.scan.drivers.clone();
    assert_eq!(drivers, ["Fake", "PipeWire"], "PipeWire in the combo");
    f.with(|a, h| a.devices_action(h, win, DevicesAction::Driver(1)));
    let s = &f.app.audio_settings;
    assert_eq!(
        (s.device_type.as_str(), s.output_device.as_str()),
        ("PipeWire", "Default"),
        "the driver and its default device kept"
    );
    assert_eq!(
        f.app.audio.device.as_ref().map(|d| d.name.as_str()),
        Some("Default"),
        "the engine runs on it"
    );
}

/// The app on "speakers" with "phones" (two outputs) plugged in beside it.
fn fixture_with_phones() -> Fixture {
    let mut f = fixture();
    let mut phones = FakeDevice::interface("phones", 0, 2);
    phones.info.default_buffer_frames = 128;
    let both = zonus_io_api::fake::FakeAudioBackend::new(vec![
        FakeDevice::interface("speakers", 2, 2),
        phones,
    ]);
    f.app.settings_ui.audio.io.as_mut().unwrap().audio = vec![Arc::new(both)];
    f
}

/// A settings file in a fresh folder; the path to hand to the file dialog.
fn settings_file(tag: &str, text: Option<&AudioSettings>) -> std::path::PathBuf {
    let dir = std::env::temp_dir().join(format!("zonus-import-{}-{tag}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join("imported.json");
    match text {
        Some(s) => s.save_to(&file).unwrap(),
        None => std::fs::write(&file, "this is not json").unwrap(),
    }
    file
}

/// Import Settings through the Devices tab's button, the file dialog answering `file`.
fn import(f: &mut Fixture, file: std::path::PathBuf) {
    use zonus_app_ui::audio_devices_view::DevicesAction;
    let win = f.app.settings_ui.audio.window().unwrap();
    f.s.files.push_back(vec![file]);
    f.with(|a, h| a.devices_action(h, win, DevicesAction::Import));
}

/// C++ `DevicesTableComponent::importSettings`: the file is not only adopted, it is applied -- the
/// main device is opened at the imported rate, the satellites follow, the project takes the rate
/// and the bit depth, the busses resolve on the devices now open and the status says so.
#[test]
fn importing_settings_opens_the_imported_devices_and_applies_the_format() {
    let mut f = fixture_with_phones();
    f.command(commands::AUDIO_SETTINGS);
    let before = (
        f.app.audio.device.as_ref().map(|d| d.name.clone()),
        f.app.session.project.sample_rate(),
        f.app.session.project.record_bit_depth(),
    );
    println!("before: {before:?}");
    assert_eq!(before.0.as_deref(), Some("speakers"));

    let file = AudioSettings {
        device_type: "Fake".into(),
        output_device: "phones".into(),
        extra_output_devices: vec!["speakers".into()],
        sample_rate: 96_000.0,
        record_bit_depth: 32,
        output_busses: vec![
            zonus_app_core::audio_settings::AudioBus::contiguous("Phones", 0, 2),
            // On a device this machine lacks: kept, unbound.
            zonus_app_core::audio_settings::AudioBus {
                name: "Rack".into(),
                channels: vec![0, 1],
                device: "rack".into(),
            },
        ],
        ..AudioSettings::default()
    };
    let path = settings_file("applied", Some(&file));
    import(&mut f, path);

    let device = f.app.audio.device.as_ref().map(|d| d.name.clone());
    let config = f
        .app
        .audio
        .config
        .as_ref()
        .map(|c| (c.sample_rate, c.max_frames));
    let sats: Vec<String> = f
        .app
        .audio
        .handle
        .satellite_outputs()
        .map(|s| s.name.clone())
        .collect();
    let (rate, bits) = (
        f.app.session.project.sample_rate(),
        f.app.session.project.record_bit_depth(),
    );
    let bound =
        |name: &str| (f.app.session.project.bus_bindings().output(name)).map(<[i32]>::to_vec);
    let status = f.app.audio_ui_status();
    println!(
        "main {device:?} at {config:?}; satellites {sats:?}; project {rate} Hz {bits} bit; \
         Phones -> {:?}, Rack -> {:?}; status {status:?}",
        bound("Phones"),
        bound("Rack")
    );
    assert_eq!(
        device.as_deref(),
        Some("phones"),
        "the imported main device"
    );
    assert_eq!(config, Some((96_000, 128)), "opened at the imported rate");
    assert_eq!(sats, ["speakers"], "the imported extra output device");
    assert_eq!((rate, bits), (96_000.0, 32), "the project takes the format");
    assert_eq!(f.app.audio_settings.output_device, "phones");
    assert_eq!(
        bound("Phones"),
        Some(vec![0, 1]),
        "a bus on the open device resolves"
    );
    assert_eq!(
        bound("Rack"),
        None,
        "a bus on an absent device stays unbound"
    );
    assert!(
        status.starts_with("Imported audio settings from imported.json"),
        "{status}"
    );
    assert_eq!(
        f.app.settings_ui.audio.devices.scan.outputs,
        ["speakers", "phones"],
        "rescanned"
    );
}

/// A file that is not settings changes nothing and says so (the message the page always had); a
/// main device this machine does not have keeps the running one and says which was missing.
#[test]
fn importing_a_bad_file_or_an_absent_device_changes_nothing_and_says_why() {
    let mut f = fixture_with_phones();
    f.command(commands::AUDIO_SETTINGS);
    let rate = f.app.session.project.sample_rate();
    let bad = settings_file("bad", None);
    import(&mut f, bad);
    let status = f.app.audio_ui_status();
    println!("invalid: status {status:?}");
    assert!(
        status.contains("Import failed (not valid settings JSON): imported.json"),
        "{status}"
    );
    assert_eq!(f.app.session.project.sample_rate(), rate);
    assert_eq!(
        f.app.audio.device.as_ref().map(|d| d.name.as_str()),
        Some("speakers")
    );

    let file = AudioSettings {
        output_device: "ghost".into(),
        sample_rate: 96_000.0,
        record_bit_depth: 16,
        ..AudioSettings::default()
    };
    let path = settings_file("absent", Some(&file));
    import(&mut f, path);
    let status = f.app.audio_ui_status();
    let device = f.app.audio.device.as_ref().map(|d| d.name.clone());
    println!(
        "absent: main {device:?}, project {} Hz {} bit, status {status:?}",
        f.app.session.project.sample_rate(),
        f.app.session.project.record_bit_depth()
    );
    assert_eq!(
        device.as_deref(),
        Some("speakers"),
        "the running device stays"
    );
    assert!(
        status.contains("ghost"),
        "names the missing device: {status}"
    );
    assert!(
        status.starts_with("Imported audio settings from"),
        "{status}"
    );
    assert_eq!(
        f.app.session.project.record_bit_depth(),
        16,
        "the format still applies"
    );
}

/// Export says where it wrote; a failed one says so.
#[test]
fn exporting_settings_says_where_they_went() {
    use zonus_app_ui::audio_devices_view::DevicesAction;
    let mut f = fixture_with_phones();
    f.command(commands::AUDIO_SETTINGS);
    let win = f.app.settings_ui.audio.window().unwrap();
    let dir = std::env::temp_dir().join(format!("zonus-export-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    f.s.saves.push_back(dir.join("mine"));
    f.with(|a, h| a.devices_action(h, win, DevicesAction::Export));
    let status = f.app.audio_ui_status();
    println!("export: {status:?}");
    assert!(
        status.starts_with("Exported audio settings to mine.json"),
        "{status}"
    );
    assert!(dir.join("mine.json").exists());
    let _ = std::fs::remove_dir_all(&dir);
}

/// A device name longer than its column stays on one line inside its row (it wrapped, its lines
/// drawn over the rows beside it); a screen reader still gets the whole of it.
#[test]
fn a_long_device_name_stays_on_one_line_in_its_row() {
    let long = "Speakers/Headphones (Realtek High Definition Audio)";
    let mut f = Fixture::with_device(FakeDevice::interface(long, 2, 2));
    f.app.settings_ui.audio.io = Some(Io {
        audio: vec![Arc::new(f.backend.clone())],
        midi: Some(Arc::new(FakeMidiBackend::new(vec![port(
            "Keys",
            MidiDirection::Input,
        )]))),
    });
    f.command(commands::AUDIO_SETTINGS);
    let win = f.app.settings_ui.audio.window().unwrap();
    f.h.set_window(win);
    f.h.frame();
    snapshot_window_into(&mut f, win, "ZONUS_SETTINGS_SNAPSHOT", "-audio-long-name");
    let labels = f.h.access().all(Role::Label);
    let bounds = |text: &str| {
        labels
            .iter()
            .find(|n| n.node.value() == Some(text))
            .unwrap_or_else(|| panic!("no label {text:?}"))
            .bounds
            .expect("laid out")
    };
    let (name, short) = (bounds(long), bounds("Keys"));
    println!("long {name:?}, short {short:?}");
    assert_eq!(name.h, short.h, "one line");
    assert!(name.w <= 180.0, "inside the Device column");
    // The pointer resting on a name says the whole of a shortened one, nothing on one that fits.
    let mut tip = |r: zonus_ui::Rect| {
        f.h.move_to(zonus_ui::Point::new(r.x + 5.0, r.y + r.h / 2.0));
        f.h.advance(std::time::Duration::from_secs(2));
        let id = f.h.ui.tooltip(win)?;
        f.h.ui
            .with_widget::<zonus_ui::Tooltip, _>(id, |w, _| w.text().to_string())
    };
    assert_eq!(tip(name).as_deref(), Some(long));
    assert_eq!(tip(short), None);
}

/// The ASIO Compatible Logo and Steinberg's notice stand in the tab while ASIO is the driver, and go
/// when another is chosen.
#[test]
fn the_asio_logo_shows_while_asio_is_the_driver() {
    use zonus_app_ui::audio_devices_view::DevicesAction;
    use zonus_io_api::fake::{FakeAudioBackend, FakeDevice};
    let mut f = fixture();
    if let Some(io) = &mut f.app.settings_ui.audio.io {
        let fake = FakeAudioBackend::new(vec![FakeDevice::interface("Interface", 2, 2)]);
        io.audio
            .push(Arc::new(As(zonus_io_api::BackendKind::Asio, fake)));
    }
    f.command(commands::AUDIO_SETTINGS);
    let win = f.app.settings_ui.audio.window().unwrap();
    f.h.set_window(win);
    let drivers = f.app.settings_ui.audio.devices.scan.drivers.clone();
    assert_eq!(drivers, ["Fake", "ASIO"]);
    // The first: ASIO in the list, not chosen.
    for (chosen, shown) in [(None, false), (Some(1), true), (Some(0), false)] {
        if let Some(driver) = chosen {
            f.with(|a, h| {
                a.devices_action(h, win, DevicesAction::Driver(driver));
                a.show_audio_settings(h.ui());
            });
        }
        f.h.frame();
        if shown {
            snapshot_window_into(&mut f, win, "ZONUS_SETTINGS_SNAPSHOT", "-audio-asio");
        }
        let logo = (f.h.access().all(Role::Image).iter())
            .any(|n| n.node.label() == Some(zonus_app_ui::asio_logo::LABEL));
        let notice = (f.h.access().all(Role::Label).iter())
            .any(|n| n.node.value() == Some(zonus_app_ui::asio_logo::NOTICE));
        assert_eq!((logo, notice), (shown, shown), "driver {chosen:?}");
    }
}
