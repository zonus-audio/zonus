//! An impulse response's samples travel with the project, through the path the app takes: the IR player
//! made by the app's device factory, the project's device catalog and runtime attached as the app
//! attaches them, the response loaded into the playing instance and nowhere else (as its editor loads
//! one), the project saved as a `.zproj` folder (the save writes what the instance holds onto the
//! device's box), opened again into a fresh project and a fresh engine, and played. The response comes
//! back sample for sample, and the two plays are the same sound.

use std::path::Path;
use std::sync::Arc;

use zonus_box::{Object, Uuid, Value, json};
use zonus_device_chain::ChainedDeviceFactory;
use zonus_engine::device_adapters::FactoryCatalog;
use zonus_engine::engine::Engine;
use zonus_engine::live_callback::{EngineHandle, split};
use zonus_engine::transport::Transport;
use zonus_io_api::fake::{FakeAudioBackend, FakeDevice};
use zonus_io_api::{AudioBackend, AudioStream, DeviceId, StreamConfig};
use zonus_model::bundle;
use zonus_model::device_state;
use zonus_model::plugin::DeviceState;
use zonus_model::project::{ClipInput, Project};
use zonus_model::schema::key;
use zonus_plugin_api::PluginState;
use zonus_plugin_host::clap::HostTheme;
use zonus_wav::{SampleFormat, WavSpec};

use crate::render::{BLOCK, BUNDLE_LOCK, require_device_bundle};

const SR: f64 = 48_000.0;
const BLOCKS: usize = 40;

/// A decaying response, mono, as the base64 of little-endian `f32`.
fn response() -> String {
    let mut seed = 0x2545_f491_4f6c_dd1du64;
    let mut bytes = Vec::new();
    for i in 0..4800 {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        let v =
            ((seed >> 40) as f32 / (1u64 << 24) as f32 * 2.0 - 1.0) * (-(i as f32) / 900.0).exp();
        bytes.extend_from_slice(&v.to_le_bytes());
    }
    zonus_model::base64::encode(&bytes)
}

/// `state` (a device's whole state) with a response of one channel, `data`, named `name`.
fn with_impulse(state: &[u8], data: &str, name: &str) -> Vec<u8> {
    let doc = json::parse(std::str::from_utf8(state).unwrap()).expect("a device state");
    let impulse = Object::new()
        .with("name", name)
        .with("sampleRate", SR)
        .with(
            "channels",
            [data].into_iter().map(Value::from).collect::<Value>(),
        );
    let doc = doc
        .as_object()
        .cloned()
        .unwrap()
        .with("extra", Object::new().with("impulse", impulse));
    json::to_string(&doc.into(), json::Spacing::Compact).into_bytes()
}

struct Live {
    backend: FakeAudioBackend,
    dev: DeviceId,
    _stream: Box<dyn AudioStream>,
    handle: EngineHandle,
}

impl Live {
    /// The app's engine on a fake device, its factory the app's chain over `bundles`, and the
    /// project attached to it as the app attaches one.
    fn attach(project: &mut Project, bundles: &[std::path::PathBuf]) -> Live {
        let device = FakeDevice::interface("fake", 0, 2);
        let dev = device.info.id.clone();
        let backend = FakeAudioBackend::new(vec![device]);
        let (cb, mut handle) = split(Engine::new(Arc::new(Transport::new())));
        let config = StreamConfig {
            sample_rate: SR as u32,
            buffer_frames: BLOCK as u32,
            input_channels: vec![],
            output_channels: vec![0, 1],
        };
        let mut stream = backend.open(&dev, &config, Box::new(cb)).unwrap();
        stream.start().unwrap();
        let theme = HostTheme::default();
        handle.set_device_factory(Some(Box::new(ChainedDeviceFactory::open(
            bundles,
            &[],
            &theme,
        ))));
        let catalog =
            FactoryCatalog::new(Box::new(ChainedDeviceFactory::open(bundles, &[], &theme)));
        project.set_device_catalog(Some(Box::new(catalog)));
        project.set_device_runtime(Some(Box::new(handle.running_devices())));
        Live {
            backend,
            dev,
            _stream: stream,
            handle,
        }
    }

    /// Both channels of `blocks` played from the start.
    fn play(&mut self, blocks: usize) -> [Vec<f32>; 2] {
        self.handle.transport().play();
        self.backend.pump(&self.dev, blocks);
        self.handle.collect();
        [0, 1].map(|ch| self.backend.take_output(&self.dev, ch))
    }

    /// The playing instance's whole state.
    fn state_of(&mut self, device: Uuid) -> Vec<u8> {
        let mut set = self.handle.devices_mut().expect("the playing devices");
        let d = set.get_mut(device).expect("the IR player plays");
        let state = d.instance_mut().unwrap().save_state().unwrap();
        state.get(PluginState::DATA).unwrap().to_vec()
    }
}

/// A project of one track holding a clip of clicks, and the IR player on it.
fn project(dir: &Path) -> (Project, Uuid) {
    let wav = dir.join("clicks.wav");
    let frames = BLOCKS * BLOCK;
    let ch: Vec<f32> = (0..frames)
        .map(|i| if i % 4000 == 17 { 0.8 } else { 0.0 })
        .collect();
    let spec = WavSpec {
        channels: 2,
        sample_rate: SR as u32,
        format: SampleFormat::Float32,
    };
    zonus_wav::write_file(&wav, spec, None, &[&ch, &ch]).unwrap();
    let mut p = Project::new();
    p.set_sample_rate(SR);
    let t = p.add_track("IR", Uuid::nil());
    let clip = ClipInput {
        name: "clicks".into(),
        length: frames as i64,
        source_rate: SR,
        media: wav.to_string_lossy().into_owned(),
        ..ClipInput::default()
    };
    assert!(!p.add_clip(t, &clip, "").is_nil(), "the clip is placed");
    p.ensure_master_track();
    (p, t)
}

#[test]
fn an_impulse_responses_samples_travel_with_the_project_through_the_apps_path() {
    let bundles = [require_device_bundle()];
    let _one_main_thread = BUNDLE_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let dir = std::env::temp_dir().join(format!("zonus-ir-project-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    // The IR player on a track, playing, its response loaded into the instance alone.
    let (mut p, t) = project(&dir);
    let mut live = Live::attach(&mut p, &bundles);
    let d = p.add_effect(t, "irplayer");
    assert!(!d.is_nil(), "the catalog made the IR player");
    live.handle.rebuild(&mut p).unwrap();
    let name = "\u{17d}ilina hall";
    let data = response();
    let loaded = with_impulse(&live.state_of(d), &data, name);
    {
        let mut set = live.handle.devices_mut().unwrap();
        let instance = set.get_mut(d).unwrap().instance_mut().unwrap();
        instance
            .load_state(&PluginState::new().with(PluginState::DATA, loaded))
            .expect("the IR player takes the state");
    }
    assert!(
        !p.graph().get_box(d).unwrap().has(key::PLUGIN_STATE),
        "the response is in the instance, not on the box"
    );
    let first = live.play(BLOCKS);

    // Saved: the save writes the instance's state onto the box, and the file has it.
    let folder = dir.join("ir.zproj");
    bundle::save_folder(&mut p, SR, &folder).expect("saved");
    let manifest = std::fs::read_to_string(folder.join("project.json")).unwrap();
    let on_box = DeviceState::of(p.graph().get_box(d).unwrap()).expect("a whole state");
    let saved = device_state::extra(on_box.data(), "impulse");
    assert_eq!(saved.get("name").to_text(), name);
    assert!(
        manifest.contains(&zonus_model::base64::encode(on_box.data())),
        "and the file has it"
    );
    drop(live);

    // Opened again, in a fresh project and a fresh engine.
    let mut q = Project::new();
    bundle::load_folder(&mut q, &folder).expect("opened");
    let mut again = Live::attach(&mut q, &bundles);
    again.handle.rebuild(&mut q).unwrap();
    let back = again.state_of(d);
    let restored = device_state::extra(&back, "impulse");
    let samples = restored.get("channels").as_array().expect("channels");
    assert_eq!(samples.len(), 1);
    assert_eq!(samples[0].to_text(), data, "sample for sample");
    assert_eq!(restored, saved, "and everything beside them");
    let second = again.play(BLOCKS);
    let worst = first
        .iter()
        .zip(&second)
        .flat_map(|(a, b)| a.iter().zip(b).map(|(x, y)| (x - y).abs()))
        .fold(0.0f32, f32::max);
    let peak = first.iter().flatten().fold(0.0f32, |m, v| m.max(v.abs()));
    println!("the two plays: peak {peak:.4}, worst difference {worst:e}");
    // Clicks of 0.8 through a response normalised to an energy of 1/64 come out near 0.01, where a
    // wire would pass the 0.8.
    assert!(
        peak > 0.005 && peak < 0.1,
        "the clicks heard through the response, not through a wire"
    );
    assert_eq!(worst, 0.0, "the same sound");
    drop(again);
    let _ = std::fs::remove_dir_all(&dir);
}
