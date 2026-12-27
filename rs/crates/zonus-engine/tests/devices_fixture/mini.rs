//! A fake Zonus device with a miniature: the fake gain behind a Zonus extension that draws its
//! background, has handle 0 on the left half and 1 on the right, and whose drag sets `gain` to the
//! height fraction of the point. And the fake gain with a scripted editor (`Script`): what a test
//! queues is what the plug-in says at its next main-thread turn, its values moved as an editor
//! would move them. Also included by the app's mixer GUI test, which uses only the miniature.
#![allow(dead_code)]

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use zonus_plugin_api::fake::FakeGain;
use zonus_plugin_api::zonus::{KeyForwarder, Preset, SidechainInput, TagGroup, ZonusDevice};
use zonus_plugin_api::{
    AudioPortLayout, NotePorts, Notification, ParamId, ParamInfo, PluginDescriptor, PluginEditor,
    PluginInstance, PluginProcessor, PluginResult, ProcessSpec,
};

pub struct MiniGain {
    inner: FakeGain,
    zonus: Option<MiniZonus>,
    script: Option<Script>,
}

/// What a scripted editor says at the plug-in's next main-thread turn, and how many turns it had.
#[derive(Clone, Default)]
pub struct Script {
    pub notes: Rc<RefCell<Vec<Notification>>>,
    pub turns: Rc<Cell<u32>>,
    pub next_latency: Rc<Cell<u32>>,
    pub activations: Rc<Cell<u32>>,
}

impl MiniGain {
    pub fn new(live: bool) -> Self {
        Self {
            inner: FakeGain::new(),
            zonus: Some(MiniZonus { live }),
            script: None,
        }
    }

    pub fn scripted(script: Script) -> Self {
        Self {
            inner: FakeGain::new(),
            zonus: None,
            script: Some(script),
        }
    }
}

struct MiniZonus {
    live: bool,
}

impl ZonusDevice for MiniZonus {
    fn persistent_id(&self) -> &str {
        "fake.mini"
    }
    fn factory_presets(&self) -> Vec<Preset> {
        Vec::new()
    }
    fn user_presets(&self) -> Vec<Preset> {
        Vec::new()
    }
    fn save_user_preset(&mut self, _: &str) -> bool {
        false
    }
    fn delete_user_preset(&mut self, _: &str) -> bool {
        false
    }
    fn tag_vocabulary(&self) -> Vec<TagGroup> {
        Vec::new()
    }
    fn gain_reduction_db(&self) -> Option<f32> {
        None
    }
    fn sidechain_inputs(&self) -> Vec<SidechainInput> {
        Vec::new()
    }
    fn has_mini_view(&self) -> bool {
        true
    }
    fn mini_view_is_live(&self) -> bool {
        self.live
    }
    fn render_mini_view(
        &mut self,
        pixels: &mut [u8],
        w: u32,
        h: u32,
        stride: usize,
        bg: u32,
    ) -> bool {
        let [a, r, g, b] = bg.to_be_bytes();
        for row in pixels.chunks_mut(stride).take(h as usize) {
            for px in row.chunks_mut(4).take(w as usize) {
                px.copy_from_slice(&[b, g, r, a]);
            }
        }
        true
    }
    fn mini_view_handle_at(&self, w: u32, h: u32, x: i32, y: i32) -> Option<u32> {
        let inside = (0..w as i32).contains(&x) && (0..h as i32).contains(&y);
        inside.then_some(u32::from(x >= w as i32 / 2))
    }
    fn mini_view_drag_to(&self, handle: u32, _: u32, h: u32, _: i32, y: i32) -> Vec<(String, f64)> {
        let key = if handle == 0 { "gain" } else { "other" };
        vec![(key.into(), (f64::from(y) / f64::from(h)).clamp(0.0, 1.0))]
    }
    fn set_key_forwarder(&mut self, _: KeyForwarder) {}
}

impl PluginInstance for MiniGain {
    fn descriptor(&self) -> &PluginDescriptor {
        self.inner.descriptor()
    }
    fn audio_ports(&self) -> AudioPortLayout {
        self.inner.audio_ports()
    }
    fn note_ports(&self) -> NotePorts {
        self.inner.note_ports()
    }
    fn params(&self) -> Vec<ParamInfo> {
        self.inner.params()
    }
    fn param_value(&self, id: ParamId) -> Option<f64> {
        self.inner.param_value(id)
    }
    fn format_param(&self, id: ParamId, value: f64) -> String {
        self.inner.format_param(id, value)
    }
    fn set_param(&mut self, id: ParamId, value: f64) {
        self.inner.set_param(id, value);
    }
    fn latency_frames(&self) -> u32 {
        self.inner.latency_frames()
    }
    fn tail_frames(&self) -> Option<u32> {
        self.inner.tail_frames()
    }
    fn activate(&mut self, spec: &ProcessSpec) -> PluginResult<Box<dyn PluginProcessor>> {
        if let Some(script) = &self.script {
            script.activations.set(script.activations.get() + 1);
            self.inner = std::mem::take(&mut self.inner).with_latency(script.next_latency.get());
        }
        self.inner.activate(spec)
    }
    fn deactivate(&mut self, processor: Box<dyn PluginProcessor>) {
        self.inner.deactivate(processor);
    }
    fn save_state(&mut self) -> PluginResult<zonus_plugin_api::PluginState> {
        self.inner.save_state()
    }
    fn load_state(&mut self, state: &zonus_plugin_api::PluginState) -> PluginResult<()> {
        self.inner.load_state(state)
    }
    fn editor(&mut self) -> Option<&mut dyn PluginEditor> {
        self.inner.editor()
    }
    fn zonus(&mut self) -> Option<&mut dyn ZonusDevice> {
        self.zonus.as_mut().map(|z| z as &mut dyn ZonusDevice)
    }
    fn on_main_thread(&mut self) {
        if let Some(s) = &self.script {
            s.turns.set(s.turns.get() + 1);
        }
    }
    fn drain_notifications(&mut self, sink: &mut dyn FnMut(Notification)) {
        self.inner.drain_notifications(sink);
        let Some(s) = self.script.clone() else {
            return;
        };
        for n in s.notes.borrow_mut().drain(..) {
            if let Notification::ParamValue { id, value } = n {
                self.inner.set_param(id, value); // the editor moved it
            }
            sink(n);
        }
    }
}
