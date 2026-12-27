//! A device that rings for ever: once it has heard a signal it plays a steady 0.25 whatever comes
//! in, and its `reset` does nothing -- what the Zonus devices do on a reset (`ClapDevicePlugin::
//! reset`), and what the VST3, LV2 and JSFX hosts do. Only activating it again silences it. It
//! counts its activations, so a test can tell a panic reactivated it.
#![allow(dead_code)]

use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use zonus_plugin_api::{
    AudioPort, AudioPortLayout, Format, NotePorts, Notification, ParamId, ParamInfo,
    PluginDescriptor, PluginEditor, PluginInstance, PluginProcessor, PluginResult, ProcessIo,
    ProcessSpec, ProcessStatus,
};

/// The level it rings at.
pub const RING: f32 = 0.25;

pub struct Ring {
    descriptor: PluginDescriptor,
    pub activations: Arc<AtomicUsize>,
}

impl Ring {
    pub fn new(activations: Arc<AtomicUsize>) -> Self {
        Self {
            descriptor: PluginDescriptor {
                format: Format::Fake,
                id: "fake.ring".into(),
                name: "Ring".into(),
                vendor: "Zonus tests".into(),
                version: "1".into(),
                features: vec!["audio-effect".into()],
                description: String::new(),
                path: PathBuf::from("/fake/ring"),
            },
            activations,
        }
    }
}

struct RingProcessor {
    ringing: bool,
}

impl PluginProcessor for RingProcessor {
    fn process(&mut self, io: &mut ProcessIo<'_>) -> ProcessStatus {
        let n = io.frames;
        let heard = io
            .inputs
            .first()
            .is_some_and(|p| p.channels.iter().any(|c| c[..n].iter().any(|v| *v != 0.0)));
        self.ringing |= heard;
        let level = if self.ringing { RING } else { 0.0 };
        for out in io.outputs[0].channels.iter_mut() {
            out[..n].fill(level);
        }
        ProcessStatus::Continue
    }
    /// Nothing: a reset does not silence it.
    fn reset(&mut self) {}
}

impl PluginInstance for Ring {
    fn descriptor(&self) -> &PluginDescriptor {
        &self.descriptor
    }
    fn audio_ports(&self) -> AudioPortLayout {
        let port = AudioPort {
            name: "Main".into(),
            channels: 2,
            main: true,
            sidechain: false,
        };
        AudioPortLayout {
            inputs: vec![port.clone()],
            outputs: vec![port],
        }
    }
    fn note_ports(&self) -> NotePorts {
        NotePorts::default()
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
        None
    }
    fn activate(&mut self, _spec: &ProcessSpec) -> PluginResult<Box<dyn PluginProcessor>> {
        self.activations.fetch_add(1, Ordering::SeqCst);
        Ok(Box::new(RingProcessor { ringing: false }))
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
