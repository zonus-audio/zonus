//! Automation write passes (`ProjectAutomationRuntime.cpp`, the write half): a lane in Touch, Latch
//! or Write records what a control does while the transport rolls, and the pass is thinned and
//! merged into the envelope when it closes -- one undo step per pass.
//!
//! A pass is OPEN from the grab, not from the first sample: an open lane stands its envelope aside
//! (`is_automation_reading_now` and the engine's bindings both skip it), or the hand would move a
//! control the old envelope was still overriding and could not hear what it performed. The passes
//! are session state, never saved and never undoable.
//!
//! Lanes a MIDI controller writes are `automation_cc_write.rs`; this pump skips them.

use std::collections::BTreeMap;

use zonus_box::Uuid;

use super::Project;
use crate::automation_curve::{AutomationPoint, HOLD};
use crate::automation_target::AutoMode;
use crate::automation_write as autowrite;

/// The open passes, by lane: each is the run sampled so far.
pub(crate) type WritePasses = BTreeMap<Uuid, Vec<AutomationPoint>>;

impl Project {
    /// Opens a pass on `lane`. True when it was not open before -- the envelope has just stood
    /// aside, so the engine takes the lanes again.
    ///
    /// A pass already open is kept, not restarted: C++ cleared it here, so grabbing a fader in a
    /// lane latched or in Write threw away everything written since the transport started.
    pub fn begin_automation_write(&mut self, lane: Uuid) -> bool {
        if !self.is_lane(lane) || self.write_passes.contains_key(&lane) {
            return false;
        }
        self.write_passes.insert(lane, Vec::new());
        true
    }

    /// A sample of an open pass at `pos`. A position going backwards (the transport looped) starts
    /// the run again, or the curve would sort it into the middle and draw a fold; a second sample at
    /// one position replaces the first -- the later one is the truth.
    pub fn write_automation_value(&mut self, lane: Uuid, pos: i64, value: f64) {
        let Some(pass) = self.write_passes.get_mut(&lane) else {
            return;
        };
        if pass.last().is_some_and(|p| pos < p.pos) {
            pass.clear();
        }
        match pass.last_mut() {
            Some(p) if p.pos == pos => p.value = value,
            _ => pass.push(AutomationPoint::new(pos, value)),
        }
    }

    /// Open, not non-empty: a pass is open from the grab, before it has written anything.
    pub fn is_writing_automation(&self, lane: Uuid) -> bool {
        self.write_passes.contains_key(&lane)
    }

    pub fn open_write_lanes(&self) -> Vec<Uuid> {
        self.write_passes.keys().copied().collect()
    }

    /// Closes the pass on `lane`, committing it when it holds two samples or more. True when it
    /// was open: either way the envelope is back in force and the engine takes the lanes again.
    ///
    /// A Touch pass is CLOSED with one more point a sample past the last, holding what the envelope
    /// said there before the pass, so the control comes back after the release. Latch and Write are
    /// not: holding what was left, to the end, is what separates them from Touch.
    pub fn end_automation_write(&mut self, lane: Uuid) -> bool {
        let Some(pass) = self.write_passes.remove(&lane) else {
            return false;
        };
        if pass.len() < 2 {
            return true; // a touch that never moved is not a pass
        }
        let before = self.automation_curve(lane);
        let mut written = autowrite::thin(&pass, self.automation_write_tolerance(lane));
        if self.automation_mode(lane) == AutoMode::Touch
            && !before.is_empty()
            && let Some(last) = written.last()
        {
            let at = last.pos + 1;
            written.push(AutomationPoint {
                pos: at,
                value: before.value_at(at),
                curve: HOLD,
                tension: 0.0,
            });
        }
        self.set_automation_points(lane, autowrite::merge_write(before.points(), &written));
        true
    }

    /// Every open pass closed (the transport stopped). True when there was one.
    pub fn end_all_automation_writes(&mut self) -> bool {
        let open = self.open_write_lanes();
        for &lane in &open {
            self.end_automation_write(lane);
        }
        !open.is_empty()
    }

    /// The hand for Latch and Write, once a frame: they go on recording while nothing is touched.
    /// `live` reads a control's value as it is heard (the runtime's, which a held control has and
    /// its box does not yet). Stopping closes every pass, which makes "roll, perform, stop" one
    /// undo step. True when a pass opened or closed: the engine takes the lanes again.
    ///
    /// Touch is not this loop's: a touched control reports its own moves, and sampling it here too
    /// put two sources into one pass -- C++ drew that as a comb between the two values.
    pub fn pump_automation_writes(
        &mut self,
        pos: i64,
        rolling: bool,
        live: &dyn Fn(Uuid, &str) -> Option<f64>,
    ) -> bool {
        if !rolling {
            return self.end_all_automation_writes();
        }
        let mut changed = false;
        for track in self.tracks() {
            for lane in self.track_automation_lanes(track) {
                let mode = self.automation_mode(lane);
                if mode == AutoMode::Touch || self.automation_source_cc(lane) >= 0 {
                    continue;
                }
                let open = self.is_writing_automation(lane);
                if !autowrite::should_write(mode, true, open, open) {
                    continue;
                }
                let owner = self.automation_owner_of(lane);
                let k = self.automation_key(lane);
                let Some(value) = live(owner, &k).or_else(|| self.live_automation_value(owner, &k))
                else {
                    continue;
                };
                // Write mode arms itself as the transport rolls.
                changed |= self.begin_automation_write(lane);
                self.write_automation_value(lane, pos, value);
            }
        }
        changed
    }

    /// What a pass is thinned to: a thousandth of the control's travel, or of unity where the model
    /// states no range (a fader) -- well under the smallest step anyone can hear.
    pub fn automation_write_tolerance(&self, lane: Uuid) -> f64 {
        let owner = self.automation_owner_of(lane);
        self.automation_range(owner, &self.automation_key(lane))
            .map_or(0.001, |(lo, hi)| (hi - lo).abs() * 0.001)
    }
}
