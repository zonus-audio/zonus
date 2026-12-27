//! One device's own settings, graph side (`ProjectFx.cpp`, `ProjectFxChannels.cpp`): mix and the
//! block flags, parameters and presets, the mixer preview, its channel window and sidechain feeds.
//! Every value is real (denormalised), and nothing here touches a frozen track's devices.

use std::collections::BTreeMap;

use zonus_box::{Uuid, Value, uuid_from_str, uuid_to_string};

use super::Project;
use crate::plugin::DeviceState;
use crate::schema::{self, key};

/// C++ `engine::kAllChannels`: a device working on the whole track.
pub const ALL_CHANNELS: i32 = -1;

impl Project {
    /// Sets on an unlocked device box, as one set (no transaction of its own, as in C++).
    fn set_on_device(&mut self, device: Uuid, k: &str, v: impl Into<Value>) {
        if !self.is_device_edit_locked(device) && self.device_box(device).is_some() {
            self.graph.set(device, k, v);
        }
    }

    /// Several sets on an unlocked device box as one undo step.
    fn set_on_device_in_step(&mut self, device: Uuid, values: Vec<(String, Value)>) {
        if self.is_device_edit_locked(device) || self.device_box(device).is_none() {
            return;
        }
        self.graph.begin_transaction();
        for (k, v) in values {
            self.graph.set(device, &k, v);
        }
        self.graph.commit_transaction();
    }

    pub fn set_effect_mix(&mut self, device: Uuid, wet: f32) {
        self.set_on_device(device, key::MIX, f64::from(wet.clamp(0.0, 1.0)));
    }

    /// The block's dry path and the device's own `drymute` switch, one decision and one step. The
    /// parameter is written whether or not the box has it: an older box never would.
    pub fn set_effect_dry_muted(&mut self, device: Uuid, muted: bool) {
        self.set_on_device_in_step(
            device,
            vec![
                (key::DRY_MUTE.into(), muted.into()),
                (
                    schema::param_key("drymute"),
                    (if muted { 1.0 } else { 0.0 }).into(),
                ),
            ],
        );
    }

    pub fn set_effect_bypassed(&mut self, device: Uuid, bypassed: bool) {
        self.set_on_device(device, key::BYPASS, bypassed);
    }

    pub fn set_effect_muted(&mut self, device: Uuid, muted: bool) {
        self.set_on_device(device, key::MUTED, muted);
    }

    pub fn set_effect_soloed(&mut self, device: Uuid, soloed: bool) {
        self.set_on_device(device, key::SOLOED, soloed);
    }

    // --- parameters and presets ------------------------------------------------------------------

    pub fn set_effect_param(&mut self, device: Uuid, param: &str, value: f32) {
        self.set_on_device(device, &schema::param_key(param), f64::from(value));
    }

    /// A parameter's value as view state, only where the box has none (not locked: it records what
    /// the device already holds).
    pub fn seed_effect_param(&mut self, device: Uuid, param: &str, value: f32) {
        let k = schema::param_key(param);
        if self.device_box(device).is_some_and(|b| !b.has(&k)) {
            self.graph.set_view_property(device, &k, f64::from(value));
        }
    }

    /// Several parameters of one gesture, one undo step; a single one needs no transaction.
    pub fn set_effect_params(&mut self, device: Uuid, values: &BTreeMap<String, f32>) {
        if values.len() == 1 {
            let (k, v) = values.iter().next().unwrap();
            self.set_effect_param(device, k, *v);
        } else if !values.is_empty() {
            let values = values
                .iter()
                .map(|(k, v)| (schema::param_key(k), f64::from(*v).into()))
                .collect();
            self.set_on_device_in_step(device, values);
        }
    }

    /// The preset's name and all its parameters, one undo step.
    pub fn apply_device_preset(
        &mut self,
        device: Uuid,
        preset: &str,
        values: &BTreeMap<String, f32>,
    ) {
        let mut all: Vec<(String, Value)> = vec![(key::PRESET_NAME.into(), preset.into())];
        all.extend(
            values
                .iter()
                .map(|(k, v)| (schema::param_key(k), f64::from(*v).into())),
        );
        self.set_on_device_in_step(device, all);
    }

    pub fn device_preset_name(&self, device: Uuid) -> String {
        self.device_box(device)
            .map(|b| b.get(key::PRESET_NAME).to_text())
            .unwrap_or_default()
    }

    // --- the state beyond the parameters ----------------------------------------------------------

    /// A built-in device's whole state: the running one's, else what its box holds (empty for
    /// neither).
    pub fn device_state(&self, device: Uuid) -> Vec<u8> {
        let Some(b) = self.device_box(device) else {
            return Vec::new();
        };
        let running = self
            .device_runtime
            .as_ref()
            .and_then(|rt| rt.whole_state(b));
        running
            .filter(|s| !s.stand_in)
            .map(|s| s.state)
            .or_else(|| DeviceState::of(b))
            .map_or_else(Vec::new, |s| s.data().to_vec())
    }

    /// The device's state replaced, one undo step: the next rebuild makes the device again from it,
    /// and so does the one after an undo. Its parameters stay the box's.
    pub fn set_device_state(&mut self, device: Uuid, state: &[u8]) {
        self.snapshot_published_device_state(device);
        self.set_on_device_in_step(
            device,
            vec![
                (
                    key::PLUGIN_STATE.into(),
                    DeviceState::of_data(state).to_value(),
                ),
                (
                    key::STATE_EDIT.into(),
                    uuid_to_string(Uuid::new_v4()).as_str().into(),
                ),
            ],
        );
    }

    // --- the mixer preview (view state, and not locked: looking is not editing) --------------------

    pub fn set_effect_mixer_preview(&mut self, device: Uuid, height: i32, show_graph: bool) {
        if self.device_box(device).is_some() {
            self.graph
                .set_view_property(device, key::VIEW_MIX_PREVIEW_H, height);
            self.graph
                .set_view_property(device, key::VIEW_MIX_GRAPH_ON, show_graph);
        }
    }

    pub fn clear_effect_mixer_preview(&mut self, device: Uuid) {
        if self.device_box(device).is_some() {
            self.graph
                .set_view_property(device, key::VIEW_MIX_PREVIEW_H, Value::Void);
            self.graph
                .set_view_property(device, key::VIEW_MIX_GRAPH_ON, Value::Void);
        }
    }

    /// (stored, height, graph on): absent height is "not stored", absent graph is off.
    pub fn effect_mixer_preview(&self, device: Uuid) -> (bool, i32, bool) {
        let Some(b) = self.device_box(device) else {
            return (false, 0, false);
        };
        let h = b.get(key::VIEW_MIX_PREVIEW_H);
        (
            !h.is_void(),
            if h.is_void() { 0 } else { h.to_int() },
            b.get(key::VIEW_MIX_GRAPH_ON).to_bool(),
        )
    }

    // --- the channel window ----------------------------------------------------------------------

    pub fn set_effect_channel_offset(&mut self, device: Uuid, first: i32) {
        self.set_on_device(device, key::CHANNEL_OFFSET, first.max(0));
    }

    /// Absent: the first pair, where every device worked before a track had a width.
    pub fn effect_channel_offset(&self, device: Uuid) -> i32 {
        self.device_box(device)
            .filter(|b| b.has(key::CHANNEL_OFFSET))
            .map_or(0, |b| b.get(key::CHANNEL_OFFSET).to_int().max(0))
    }

    /// `ALL_CHANNELS`, 0 (the device's own default) or a count; absent stays absent at the default.
    pub fn set_effect_channel_count(&mut self, device: Uuid, count: i32) {
        let count = count.max(ALL_CHANNELS);
        if self
            .device_box(device)
            .is_some_and(|b| count != 0 || b.has(key::CHANNEL_COUNT))
        {
            self.set_on_device(device, key::CHANNEL_COUNT, count);
        }
    }

    pub fn effect_channel_count(&self, device: Uuid) -> i32 {
        self.device_box(device)
            .filter(|b| b.has(key::CHANNEL_COUNT))
            .map_or(0, |b| b.get(key::CHANNEL_COUNT).to_int().max(ALL_CHANNELS))
    }

    /// Where it starts and how wide it is, one step.
    pub fn set_effect_window(&mut self, device: Uuid, first: i32, count: i32) {
        self.graph.begin_transaction();
        self.set_effect_channel_offset(device, first);
        self.set_effect_channel_count(device, count);
        self.graph.commit_transaction();
    }

    pub fn effect_all_outputs(&self, device: Uuid) -> bool {
        self.device_box(device)
            .is_some_and(|b| b.has(key::ALL_OUTPUTS) && b.get(key::ALL_OUTPUTS).to_bool())
    }

    // --- sidechain feeds -------------------------------------------------------------------------

    /// The source track (nil: none) and tap of sidechain input `input`, one choice, one step.
    pub fn set_device_sidechain_source(
        &mut self,
        device: Uuid,
        input: i32,
        source: Uuid,
        tap: i32,
    ) {
        if input < 0 {
            return;
        }
        let src = if source.is_nil() {
            String::new()
        } else {
            uuid_to_string(source)
        };
        self.set_on_device_in_step(
            device,
            vec![
                (key::sidechain_src_for(input), src.as_str().into()),
                (key::sidechain_tap_for(input), tap.clamp(0, 2).into()),
            ],
        );
    }

    pub fn device_sidechain_source(&self, device: Uuid, input: i32) -> Uuid {
        let s = self
            .device_box(device)
            .filter(|_| input >= 0)
            .map(|b| b.get(&key::sidechain_src_for(input)).to_text())
            .unwrap_or_default();
        if s.is_empty() {
            Uuid::nil()
        } else {
            uuid_from_str(&s)
        }
    }

    /// Absent is pre-fader (1): a project from before the tap fed post-FX pre-fader.
    pub fn device_sidechain_tap(&self, device: Uuid, input: i32) -> i32 {
        let k = key::sidechain_tap_for(input);
        self.device_box(device)
            .filter(|b| input >= 0 && b.has(&k))
            .map_or(1, |b| b.get(&k).to_int().clamp(0, 2))
    }
}
