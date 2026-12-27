//! Lanes a MIDI controller writes (C++ `pumpCcWrittenLane`): the other half of the control
//! surface. The surface says which physical knob sends CC 74; the LANE says CC 74 writes it, so
//! moving a parameter from hardware and recording automation are one feature -- the knob writes
//! because a pass runs, which is what a pass does to a fader.
//!
//! The runtime fills each controller lane's input as the controller arrives; this reads it once a
//! frame. **A knob has no release**, the one place hardware differs from a mouse: "still held" is
//! "something arrived in the last quarter second". Touch ends its pass when the knob goes quiet;
//! Latch and Write keep it to the stop.

use std::collections::BTreeMap;

use zonus_box::Uuid;

use super::Project;
use crate::automation_curve::{AutomationPoint, ValueRange};
use crate::automation_target::AutoMode;
use crate::automation_write as autowrite;

/// How long after its last message a controller counts as held.
pub const CC_HELD_FOR_MS: u64 = 250;

/// What the runtime says of a controller lane's input: the value it last took (0..127; -1 before
/// any) and a stamp that moves with every message.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CcReading {
    pub value: i32,
    pub stamp: u32,
}

/// Per lane: the stamp last seen, and when it last moved.
pub(crate) type CcWriteState = BTreeMap<Uuid, (u32, Option<u64>)>;

impl Project {
    /// A controller's 0..1 travel into a target's own units (C++ `automationControllerRange`): the
    /// axis the lane is drawn on, else its plain range, else 0..1. The engine plays the controller
    /// through the same range, so what is recorded is what was heard.
    pub fn automation_controller_range(&self, owner: Uuid, auto_key: &str) -> ValueRange {
        if let Some(r) = self.automation_axis(owner, auto_key) {
            return r;
        }
        match self.automation_range(owner, auto_key) {
            Some((lo, hi)) if hi > lo => ValueRange::linear(lo, hi),
            _ => ValueRange::linear(0.0, 1.0),
        }
    }

    /// The points an open pass has recorded so far (C++ `getOpenWritePoints`).
    pub fn open_write_points(&self, lane: Uuid) -> &[AutomationPoint] {
        self.write_passes.get(&lane).map_or(&[], Vec::as_slice)
    }

    /// Once a frame: every lane a controller writes, in any mode, Touch included -- a controller
    /// reports nothing like a mouse-up, so something has to notice both that it moved and that it
    /// went quiet. `read` gives a lane's input as the runtime filled it (none: no capture yet, a
    /// frame's wait). Stopping closes every pass. True when a pass opened or closed.
    pub fn pump_cc_written_lanes(
        &mut self,
        pos: i64,
        rolling: bool,
        read: &dyn Fn(Uuid) -> Option<CcReading>,
        now_ms: u64,
    ) -> bool {
        if !rolling {
            return self.end_all_automation_writes();
        }
        let mut changed = false;
        for track in self.tracks() {
            for lane in self.track_automation_lanes(track) {
                if self.automation_source_cc(lane) < 0 {
                    continue;
                }
                if let Some(r) = read(lane) {
                    changed |= self.pump_cc_written_lane(lane, pos, r, now_ms);
                }
            }
        }
        changed
    }

    fn pump_cc_written_lane(&mut self, lane: Uuid, pos: i64, r: CcReading, now_ms: u64) -> bool {
        let seen = self.cc_write_state.entry(lane).or_insert((0, None));
        if r.stamp != seen.0 {
            *seen = (r.stamp, Some(now_ms));
        }
        let held = seen
            .1
            .is_some_and(|t| now_ms.saturating_sub(t) < CC_HELD_FOR_MS);
        let mode = self.automation_mode(lane);
        let open = self.is_writing_automation(lane);
        if !autowrite::should_write(mode, true, held, open) {
            // Touch lets go when the knob goes quiet; Latch and Write keep the pass to the stop.
            if open && mode == AutoMode::Touch && !held {
                return self.end_automation_write(lane);
            }
            return false;
        }
        // 0..127 through the range the lane is DRAWN on: half travel writes half way up the lane,
        // whatever the parameter's taper.
        let norm = f64::from(r.value.clamp(0, 127)) / 127.0;
        let owner = self.automation_owner_of(lane);
        let value = self
            .automation_controller_range(owner, &self.automation_key(lane))
            .from_normalised(norm);
        let opened = self.begin_automation_write(lane);
        self.write_automation_value(lane, pos, value);
        opened
    }
}
