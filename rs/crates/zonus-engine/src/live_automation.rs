//! The live runtime's controller-written lanes: the inputs the audio thread fills as a bound
//! controller arrives, kept across rebuilds (a knob under a hand does not stop for an edit, and a
//! fresh input would read as a move), and the once-a-frame pump that turns them into write passes
//! (`Project::pump_cc_written_lanes`).

use std::sync::Arc;
use std::time::Instant;

use zonus_model::project::{CcReading, Project};

use crate::automation::CcInput;
use crate::live_callback::EngineHandle;
use crate::track::Track;

pub(crate) struct LiveAutomation {
    inputs: Vec<Arc<CcInput>>,
    clock: Instant,
}

impl Default for LiveAutomation {
    fn default() -> Self {
        Self {
            inputs: Vec::new(),
            clock: Instant::now(),
        }
    }
}

impl LiveAutomation {
    /// The tracks about to be handed over take the inputs already live for the same lane and
    /// controller, and those become the live set.
    pub(crate) fn adopt(&mut self, tracks: &mut [Track]) {
        for t in tracks.iter_mut() {
            t.adopt_cc_inputs(&self.inputs);
        }
        self.inputs = tracks
            .iter()
            .flat_map(|t| t.cc_captures().iter().map(|c| Arc::clone(&c.input)))
            .collect();
    }
}

impl EngineHandle {
    /// Once a frame while the transport is known: every lane a controller writes records what its
    /// controller did (Touch ending when it goes quiet), and stopping commits. True when a pass
    /// opened or closed: rebuild, so the engine takes the lanes again. Message thread.
    pub fn pump_cc_writes(&mut self, project: &mut Project, pos: i64, rolling: bool) -> bool {
        let now_ms = self.automation.clock.elapsed().as_millis() as u64;
        let inputs = &self.automation.inputs;
        let read = |lane| {
            inputs
                .iter()
                .find(|i| i.lane_id == lane && i.value() >= 0)
                .map(|i| CcReading {
                    value: i.value(),
                    stamp: i.stamp(),
                })
        };
        project.pump_cc_written_lanes(pos, rolling, &read, now_ms)
    }
}
