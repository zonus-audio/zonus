//! An audio device that does not open: the app starts on another driver's, a driver that fails in
//! Audio Settings leaves the one before running, and with none at all the project's devices still
//! run, so their editors open (beta 1 on Windows: "This device has no editor to show here." over
//! every plug-in, because the engine had no stream and nothing was built).

use std::sync::Arc;
use std::time::{Duration, Instant};

use zonus_io_api::fake::FakeMidiBackend;
use zonus_io_api::{
    AudioBackend, AudioCallback, AudioStream, BackendKind, DeviceEventHandler, DeviceId,
    DeviceInfo, IoError, IoResult, StreamConfig,
};

use super::*;
use crate::gui::audio_settings::Io;
use crate::gui::open_at_start;

/// A driver of `kind` with one device, which opens or is held by another program.
struct Driver {
    kind: BackendKind,
    opens: bool,
    fake: FakeAudioBackend,
}

fn driver(kind: BackendKind, device: &str, opens: bool) -> Arc<dyn AudioBackend> {
    Arc::new(Driver {
        kind,
        opens,
        fake: FakeAudioBackend::new(vec![FakeDevice::interface(device, 2, 2)]),
    })
}

impl AudioBackend for Driver {
    fn kind(&self) -> BackendKind {
        self.kind
    }
    fn devices(&self) -> IoResult<Vec<DeviceInfo>> {
        let mut all = self.fake.devices()?;
        for d in &mut all {
            d.backend = self.kind;
        }
        Ok(all)
    }
    fn open(
        &self,
        device: &DeviceId,
        config: &StreamConfig,
        callback: Box<dyn AudioCallback>,
    ) -> IoResult<Box<dyn AudioStream>> {
        if !self.opens {
            return Err(IoError::Busy("held by another program".into()));
        }
        self.fake.open(device, config, callback)
    }
    fn set_event_handler(&self, handler: DeviceEventHandler) {
        self.fake.set_event_handler(handler);
    }
}

fn named(driver: &str, device: &str) -> AudioSettings {
    AudioSettings {
        device_type: driver.into(),
        output_device: device.into(),
        ..AudioSettings::default()
    }
}

fn running(audio: &Audio) -> Option<&str> {
    audio.device.as_ref().map(|d| d.name.as_str())
}

#[test]
fn a_driver_that_does_not_open_at_the_start_leaves_the_sound_to_another() {
    let drivers = [
        driver(BackendKind::Asio, "Interface", false),
        driver(BackendKind::WasapiExclusive, "Exclusive", true),
        driver(BackendKind::Wasapi, "Speakers", true),
    ];
    let (audio, why) = open_at_start(&drivers, &named("ASIO", "Interface"));
    assert_eq!(
        running(&audio),
        Some("Speakers"),
        "not the exclusive driver"
    );
    assert!(!audio.is_unheard());
    let why = why.expect("said in the status bar");
    println!("{why}");
    assert!(why.contains("held by another program"), "{why}");
    assert!(
        why.ends_with("Playing through Speakers (Wasapi) instead."),
        "{why}"
    );

    // The one named, when it opens, with nothing to say.
    drop(audio);
    let (audio, why) = open_at_start(&drivers, &named("Wasapi", "Speakers"));
    assert_eq!((running(&audio), why), (Some("Speakers"), None));
}

#[test]
fn with_no_device_at_all_the_engine_runs_unheard_and_says_so() {
    for drivers in [
        vec![driver(BackendKind::Asio, "Interface", false)],
        Vec::new(),
    ] {
        let (audio, why) = open_at_start(&drivers, &named("ASIO", "Interface"));
        println!("{why:?}");
        assert!(why.is_some());
        assert_eq!(running(&audio), None);
        assert!(audio.is_unheard());
    }
}

/// The app started with no device, a Gain on a track of its project; None without a bundle.
fn unheard_with_a_gain() -> Option<(Fixture, zonus_box::Uuid)> {
    let bundle = super::fx::device_bundle()?;
    let mut f = Fixture::new();
    f.app.audio = Audio::without_device();
    f.app.audio.use_device_bundle(&bundle).unwrap();
    // The project given the bundle's catalog, as an opened one is.
    f.with(|a, _| a.adopt_engine()).unwrap();
    let p = &mut f.app.session.project;
    let track = p.add_track("Vox", zonus_box::Uuid::nil());
    let device = p.add_effect(track, "gain");
    assert!(!device.is_nil(), "the bundle has the gain");
    f.with(|a, h| a.fx_edited(h.ui()));
    Some((f, device))
}

fn has_editor(f: &mut Fixture, device: zonus_box::Uuid) -> bool {
    let mut set = f.app.audio.handle.devices_mut().expect("devices built");
    set.get_mut(device)
        .and_then(|d| d.instance_mut())
        .is_some_and(|i| i.editor().is_some())
}

#[test]
fn without_a_device_the_projects_devices_run_and_have_their_editors() {
    let Some((mut f, device)) = unheard_with_a_gain() else {
        println!("SKIPPED: no device bundle");
        return;
    };
    assert!(has_editor(&mut f, device), "an editor to open");
    // The test host makes no native view: the window shows the parameters, read from the running
    // device, and not the note that there is nothing to show.
    f.app.request_device_window(device);
    f.with(|a, h| {
        a.open_requested_devices(h);
        a.attach_device_editors(h);
    });
    assert_eq!(f.app.device_header(device).note, None);

    let bar = f.app.status_scene(Instant::now()).readouts;
    assert!(bar.contains("No audio device"), "{bar}");

    // What edits hand over is taken: more of them than the engine's queue holds (64), and the sets
    // before go back.
    for _ in 0..80 {
        f.with(|a, _| a.adopt_engine()).unwrap();
        let waited = Instant::now();
        while f.app.audio.handle.device_generations() > 1 {
            assert!(waited.elapsed().as_secs() < 10, "the engine takes nothing");
            f.app.audio.collect();
            std::thread::sleep(Duration::from_micros(200));
        }
    }
    let before = f.app.audio.transport().position();
    f.command(commands::TRANSPORT_PLAY_STOP);
    let waited = Instant::now();
    while f.app.audio.transport().position() <= before {
        assert!(waited.elapsed().as_secs() < 10, "the transport stands");
        std::thread::sleep(Duration::from_millis(1));
    }
}

#[test]
fn a_device_chosen_later_takes_the_engine_over_from_the_silence() {
    use zonus_app_ui::audio_devices_view::DevicesAction;
    let Some((mut f, device)) = unheard_with_a_gain() else {
        println!("SKIPPED: no device bundle");
        return;
    };
    f.app.audio_settings = named("ASIO", "Interface");
    f.app.settings_ui.audio.io = Some(io(vec![
        driver(BackendKind::Asio, "Interface", false),
        driver(BackendKind::Wasapi, "Speakers", true),
    ]));
    f.command(commands::AUDIO_SETTINGS);
    let win = f.app.settings_ui.audio.window().unwrap();
    f.with(|a, h| a.devices_action(h, win, DevicesAction::Driver(1)));
    assert_eq!(running(&f.app.audio), Some("Speakers"));
    assert!(!f.app.audio.is_unheard());
    assert!(has_editor(&mut f, device), "built for the new stream");
    let bar = f.app.status_scene(Instant::now()).readouts;
    assert!(bar.contains("SR: "), "{bar}");
}

fn io(audio: Vec<Arc<dyn AudioBackend>>) -> Io {
    Io {
        audio,
        midi: Some(Arc::new(FakeMidiBackend::new(Vec::new()))),
    }
}

#[test]
fn a_driver_that_fails_in_the_settings_leaves_the_one_before_running() {
    use zonus_app_ui::audio_devices_view::DevicesAction;
    let drivers = vec![
        driver(BackendKind::Wasapi, "Speakers", true),
        driver(BackendKind::Asio, "Interface", false),
    ];
    let mut f = Fixture::new();
    f.app.audio_settings = named("Wasapi", "Speakers");
    f.app.audio = open_at_start(&drivers, &f.app.audio_settings).0;
    f.app.settings_ui.audio.io = Some(io(drivers));
    f.command(commands::AUDIO_SETTINGS);
    let win = f.app.settings_ui.audio.window().unwrap();
    f.with(|a, h| a.devices_action(h, win, DevicesAction::Driver(1)));
    let status = f.app.audio_ui_status();
    println!("{status}");
    assert!(status.contains("held by another program"), "{status}");
    assert_eq!(running(&f.app.audio), Some("Speakers"), "still playing");
    assert!(!f.app.audio.is_unheard());
}
