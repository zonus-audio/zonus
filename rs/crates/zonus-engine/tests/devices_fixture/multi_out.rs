//! A three-output test instrument, C++'s `MultiOut` of `Tests_MultichannelFixtures.h`: "Main" on two
//! channels, "Snare" on two and "Hat" on one, each channel writing its own constant level
//! (`level_of`), so a test can tell which output reached which track channel.
#![allow(dead_code)]

use std::path::PathBuf;

use zonus_plugin_api::{
    AudioPort, AudioPortLayout, Format, NotePorts, Notification, ParamId, ParamInfo,
    PluginDescriptor, PluginEditor, PluginInstance, PluginProcessor, PluginResult, ProcessIo,
    ProcessSpec, ProcessStatus,
};

/// The level output `port` writes on its channel `ch` (C++ `MultiOut::levelOf`).
pub fn level_of(port: usize, ch: usize) -> f32 {
    0.1 * (port + 1) as f32 + 0.01 * (ch + 1) as f32
}

pub struct MultiOut {
    descriptor: PluginDescriptor,
}

impl MultiOut {
    pub fn new() -> Self {
        Self {
            descriptor: PluginDescriptor {
                format: Format::Fake,
                id: "test.multiout".into(),
                name: "Kit".into(),
                vendor: "Zonus tests".into(),
                version: "1".into(),
                features: vec!["instrument".into()],
                description: String::new(),
                path: PathBuf::from("/fake/multiout"),
            },
        }
    }

    pub fn ports() -> AudioPortLayout {
        let port = |name: &str, channels, main| AudioPort {
            name: name.into(),
            channels,
            main,
            sidechain: false,
        };
        AudioPortLayout {
            inputs: Vec::new(),
            outputs: vec![
                port("Main", 2, true),
                port("Snare", 2, false),
                port("Hat", 1, false),
            ],
        }
    }
}

impl Default for MultiOut {
    fn default() -> Self {
        Self::new()
    }
}

pub struct MultiOutProcessor;

impl PluginProcessor for MultiOutProcessor {
    fn process(&mut self, io: &mut ProcessIo<'_>) -> ProcessStatus {
        let n = io.frames;
        for (p, port) in io.outputs.iter_mut().enumerate() {
            for (ch, out) in port.channels.iter_mut().enumerate() {
                out[..n].fill(level_of(p, ch));
            }
        }
        ProcessStatus::Continue
    }
    fn reset(&mut self) {}
}

impl PluginInstance for MultiOut {
    fn descriptor(&self) -> &PluginDescriptor {
        &self.descriptor
    }
    fn audio_ports(&self) -> AudioPortLayout {
        Self::ports()
    }
    fn note_ports(&self) -> NotePorts {
        NotePorts {
            inputs: 1,
            outputs: 0,
        }
    }
    fn params(&self) -> Vec<ParamInfo> {
        Vec::new()
    }
    fn param_value(&self, _id: ParamId) -> Option<f64> {
        None
    }
    fn format_param(&self, _id: ParamId, _value: f64) -> String {
        String::new()
    }
    fn latency_frames(&self) -> u32 {
        0
    }
    fn tail_frames(&self) -> Option<u32> {
        Some(0)
    }
    fn activate(&mut self, _spec: &ProcessSpec) -> PluginResult<Box<dyn PluginProcessor>> {
        Ok(Box::new(MultiOutProcessor))
    }
    fn deactivate(&mut self, _processor: Box<dyn PluginProcessor>) {}
    fn save_state(&mut self) -> PluginResult<zonus_plugin_api::PluginState> {
        Ok(zonus_plugin_api::PluginState::new())
    }
    fn load_state(&mut self, _state: &zonus_plugin_api::PluginState) -> PluginResult<()> {
        Ok(())
    }
    fn editor(&mut self) -> Option<&mut dyn PluginEditor> {
        None
    }
    fn drain_notifications(&mut self, _sink: &mut dyn FnMut(Notification)) {}
}
