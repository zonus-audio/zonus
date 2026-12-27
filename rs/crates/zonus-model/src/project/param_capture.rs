//! A running device's own editor edits written to its box (C++ `FxParamCapture`): the engine
//! reads what the editor moved (`EngineHandle::pump_devices`) and hands it here in the box's units.
//!
//! The rules are C++'s, all about the plug-in being someone else's code:
//! - a gesture collects: what moves inside it is ONE undo step at its end, and while any gesture is
//!   open (an EQ point carries its band's frequency and gain) the step waits for the last;
//! - a hosted plug-in's burst outside a gesture -- a preset its own browser loaded -- is one step at
//!   the end of the batch (C++: at the next message); a built-in device's single move is its own;
//! - a parameter an envelope drives is not the user's to move, so nothing is captured for it;
//! - the box has no record of a hosted parameter until one is edited (the plug-in's state is its
//!   record), so the first edit writes the value it moved FROM as the baseline, as view state, for
//!   the undo of that edit to put back.

use std::collections::BTreeMap;

use zonus_box::Uuid;

use super::Project;
use crate::schema;

/// What a device's own editor did to one parameter, keyed as its box keys it (without `param.`).
#[derive(Clone, Debug, PartialEq)]
pub enum DeviceEdit {
    /// It moved to `value` from `from`, both in the box's units: plain for a built-in device,
    /// normalised 0..1 for a hosted plug-in.
    Value { key: String, value: f32, from: f32 },
    /// A gesture on it began (`true`) or ended.
    Gesture { key: String, begin: bool },
}

/// One device's capture between batches: its open gestures, what waits for them, and a hosted
/// parameter's value before an edit not yet committed.
#[derive(Clone, Debug, Default)]
pub(crate) struct ParamCapture {
    gesture: BTreeMap<String, bool>,
    pending: BTreeMap<String, f32>,
    moved_from: BTreeMap<String, f32>,
}

impl ParamCapture {
    fn gesture_open(&self) -> bool {
        self.gesture.values().any(|open| *open)
    }
}

impl Project {
    /// What device `device`'s own editor did since the last batch, written to its box by the rules
    /// above. Message thread.
    pub fn capture_device_edits(&mut self, device: Uuid, edits: &[DeviceEdit]) {
        let Some(b) = self.device_box(device) else {
            return;
        };
        let hosted = crate::plugin::is_hosted(b);
        let mut cap = self.param_captures.remove(&device).unwrap_or_default();
        for e in edits {
            match e {
                DeviceEdit::Value { key, value, from } => {
                    if self.param_automation_in_force(device, key) {
                        continue; // an envelope is driving it
                    }
                    if hosted {
                        cap.moved_from.entry(key.clone()).or_insert(*from);
                    }
                    if hosted || cap.gesture.get(key).copied().unwrap_or(false) {
                        cap.pending.insert(key.clone(), *value);
                    } else {
                        self.set_effect_param(device, key, *value);
                    }
                }
                DeviceEdit::Gesture { key, begin } => {
                    cap.gesture.insert(key.clone(), *begin);
                    if !*begin && !cap.gesture_open() {
                        self.flush_param_capture(device, &mut cap);
                    }
                }
            }
        }
        // The end of the batch is C++'s "next message": a burst no gesture collects lands now.
        if !cap.gesture_open() {
            self.flush_param_capture(device, &mut cap);
        }
        self.param_captures.insert(device, cap);
    }

    /// What waits, as one undo step; a hosted parameter's first edit seeds its baseline first.
    fn flush_param_capture(&mut self, device: Uuid, cap: &mut ParamCapture) {
        if cap.pending.is_empty() {
            return;
        }
        let values = std::mem::take(&mut cap.pending);
        for k in values.keys() {
            if let Some(from) = cap.moved_from.remove(k) {
                self.seed_effect_param(device, k, from);
            }
        }
        self.set_effect_params(device, &values);
    }

    /// Whether an envelope drives parameter `param` of `device` now (its lane in force).
    fn param_automation_in_force(&self, device: Uuid, param: &str) -> bool {
        let lane = self.find_automation_lane(device, &schema::param_key(param));
        !lane.is_nil() && self.automation_lane_in_force(lane)
    }
}
