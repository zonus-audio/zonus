//! What the device tests share: a fake factory and catalog, a DC project, renders, a live rig.
#![allow(dead_code)]

use std::path::PathBuf;
use std::sync::Arc;

use zonus_box::Uuid;
use zonus_engine::engine::Engine;
use zonus_engine::offline_renderer::{Options, render};
use zonus_engine::runtime::{BuildOptions, build_with_devices};
use zonus_engine::runtime_devices::{DeviceSet, NoDevices};
use zonus_engine::transport::Transport;
use zonus_model::devices::{DeviceCatalog, DeviceInstance};
use zonus_model::project::{ClipInput, Project};
use zonus_plugin_api::devices::{DeviceFactory, DeviceRequest};
use zonus_plugin_api::fake::FakeGain;
use zonus_plugin_api::{PluginError, PluginInstance, PluginResult};
use zonus_wav::{SampleFormat, WavSpec};

pub mod mini;
pub mod multi_out;
pub mod ring;

pub const SR: f64 = 48000.0;
pub const BLOCK: usize = 512;
pub const LEN: usize = 16 * BLOCK;

/// Makes the fake gain for the built-in id `fakegain` and the hosted id `fake.gain`, and one with a
/// sidechain input for the hosted `fake.gain.sc`, and a Zonus device with a miniature for the hosted
/// `fake.mini` (`fake.mini.live` for a live one, `mini::MiniGain`), and one with half a block of
/// latency for `fake.gain.lat`, and the fake gain with a scripted editor (`script`) for
/// `fake.scripted`, and the three-output instrument for `test.multiout` (`multi_out::MultiOut`);
/// nothing else.
#[derive(Default)]
pub struct FakeFactory {
    /// Every request, shared so a test can read it after handing the factory over.
    pub asked: std::rc::Rc<std::cell::RefCell<Vec<String>>>,
    /// What every `fake.scripted` instance's editor says, shared.
    pub script: mini::Script,
    /// Every `fake.ring` instance's activations, counted together.
    pub ring_activations: std::sync::Arc<std::sync::atomic::AtomicUsize>,
}

impl DeviceFactory for FakeFactory {
    fn create(&mut self, request: &DeviceRequest<'_>) -> PluginResult<Box<dyn PluginInstance>> {
        let name = match request {
            DeviceRequest::Native { device_id } => device_id.to_string(),
            DeviceRequest::Hosted { plugin } => plugin.id.clone(),
        };
        self.asked.borrow_mut().push(name.clone());
        match name.as_str() {
            "fakegain" | "fake.gain" => Ok(Box::new(FakeGain::new())),
            "fake.gain.sc" => Ok(Box::new(FakeGain::new().with_sidechain())),
            "fake.gain.lat" => Ok(Box::new(FakeGain::new().with_latency(BLOCK as u32 / 2))),
            "fake.mini" => Ok(Box::new(mini::MiniGain::new(false))),
            "fake.mini.live" => Ok(Box::new(mini::MiniGain::new(true))),
            "fake.scripted" => Ok(Box::new(mini::MiniGain::scripted(self.script.clone()))),
            "test.multiout" => Ok(Box::new(multi_out::MultiOut::new())),
            "fake.ring" => Ok(Box::new(ring::Ring::new(std::sync::Arc::clone(
                &self.ring_activations,
            )))),
            _ => Err(PluginError::NotFound(name)),
        }
    }
}

/// A catalog offering the built-in `fakegain`, as the device library would: its one parameter at 1.
#[derive(Debug)]
pub struct Catalog;
pub struct CatalogGain;
impl DeviceInstance for CatalogGain {
    fn params(&self) -> Vec<(String, f64)> {
        vec![("gain".into(), 1.0)]
    }
    fn set_state(&mut self, _state: &[u8]) {}
    fn set_param(&mut self, _id: &str, _value: f32) {}
    fn state_beyond_params(&self) -> Option<Vec<u8>> {
        None
    }
    fn default_output_width(&self) -> i32 {
        2
    }
}
impl DeviceCatalog for Catalog {
    fn instantiate(&self, device_id: &str) -> Option<Box<dyn DeviceInstance>> {
        (device_id == "fakegain" || device_id == "nosuch")
            .then(|| Box::new(CatalogGain) as Box<dyn DeviceInstance>)
    }
}

pub fn dc_wav(name: &str, v: f32) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("zonus-runtime-devices-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join(format!("{name}.wav"));
    let spec = WavSpec {
        channels: 2,
        sample_rate: SR as u32,
        format: SampleFormat::Float32,
    };
    let ch = vec![v; LEN];
    zonus_wav::write_file(&path, spec, None, &[&ch, &ch]).unwrap();
    path
}

/// A project of one track holding a DC clip, and that track.
pub fn project(name: &str) -> (Project, Uuid) {
    let mut p = Project::new();
    p.set_sample_rate(SR);
    p.set_device_catalog(Some(Box::new(Catalog)));
    let t = p.add_track("T", Uuid::nil());
    let wav = dc_wav(name, 0.5);
    let input = ClipInput {
        name: "dc".into(),
        length: LEN as i64,
        source_rate: SR,
        media: wav.to_string_lossy().into_owned(),
        ..ClipInput::default()
    };
    let c = p.add_clip(t, &input, "");
    assert!(!c.is_nil(), "the clip is placed");
    p.ensure_master_track();
    (p, t)
}

pub fn opts() -> BuildOptions {
    BuildOptions {
        sample_rate: SR,
        block: BLOCK,
        final_quality: true,
    }
}

/// The master mix, channel 0, with the devices `factory` makes.
pub fn render_with(p: &mut Project, factory: &mut dyn DeviceFactory) -> (Vec<f32>, DeviceSet) {
    let mut e = Engine::new(Arc::new(Transport::new()));
    let devices = build_with_devices(p, &mut e, &opts(), factory).expect("builds");
    let r = render(
        &mut e,
        &Options {
            from: 0,
            to: LEN as i64,
            tail: 0,
            track_index: -1,
        },
        &mut |_| true,
    )
    .expect("renders");
    // The processors go before the instances that own them.
    drop(e);
    (r.audio.channel(0).to_vec(), devices)
}

/// The same project without any device made (every device a stand-in), for the ratio.
pub fn dry(p: &mut Project) -> Vec<f32> {
    render_with(p, &mut NoDevices).0
}

pub fn ratio_at(wet: &[f32], dry: &[f32], i: usize) -> f32 {
    wet[i] / dry[i]
}

pub struct LiveRig {
    pub backend: zonus_io_api::fake::FakeAudioBackend,
    pub dev: zonus_io_api::DeviceId,
    pub _stream: Box<dyn zonus_io_api::AudioStream>,
    pub handle: zonus_engine::live_callback::EngineHandle,
}

pub fn live_rig(factory: FakeFactory) -> LiveRig {
    use zonus_engine::live_callback::split;
    use zonus_io_api::fake::{FakeAudioBackend, FakeDevice};
    use zonus_io_api::{AudioBackend, StreamConfig};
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
    handle.set_device_factory(Some(Box::new(factory)));
    LiveRig {
        backend,
        dev,
        _stream: stream,
        handle,
    }
}

impl LiveRig {
    /// The device of `box_id` in the playing set: the build that made its instance.
    pub fn made_in(&mut self, box_id: Uuid) -> Option<u64> {
        self.handle
            .devices_mut()
            .and_then(|s| s.get(box_id).map(|d| d.made_in()))
    }
    /// Plays `blocks` and returns channel 0.
    pub fn play(&mut self, blocks: usize) -> Vec<f32> {
        self.backend.pump(&self.dev, blocks);
        self.handle.collect();
        self.backend.take_output(&self.dev, 0)
    }
}
