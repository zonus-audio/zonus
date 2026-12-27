//! An input device opened only while a track wants one (C++ `Project::onInputNeedChanged` and
//! `AudioEngine::reopenInputPool`): the satellite inputs -- the input chosen on another device than
//! the output, and the extra ones -- open when a track is armed or monitoring and close when none
//! is. The main device keeps its own inputs, as C++ kept them. Followed on the edge only: reopening
//! under a take being recorded would cut it.

use super::ZonusApp;

impl ZonusApp {
    /// Once a turn: the satellites opened or closed when whether a track wants input changed --
    /// an arm, a monitor switch, an undo, a project opened -- and the project routed again to the
    /// devices open now.
    pub(crate) fn follow_input_need(&mut self) {
        if self.session.project.any_track_wants_input() == self.inputs_wanted {
            return;
        }
        self.open_satellites();
        if let Err(e) = self.adopt_engine() {
            eprintln!("zonus: {e}");
        }
    }
}
