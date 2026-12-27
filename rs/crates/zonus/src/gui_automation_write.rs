//! Automation write passes in the app (the C++ `automationTouchInline` / `MixerView::automationTouch`
//! and `MainComponent`'s frame pump): a held fader or pan knob opens a pass on its lane while the
//! transport rolls, its live values are the pass's samples, and Latch and Write go on recording
//! from the frame pump. A pass opening or closing changes which envelopes are in force, so the
//! engine takes the lanes again (as after every envelope edit).

use zonus_app_core::track_slots::Slot;
use zonus_box::Uuid;
use zonus_model::automation_target::AutoMode;
use zonus_model::schema::key;
use zonus_ui::Ui;

use super::ZonusApp;

/// The lane key a header or mixer control writes.
pub(crate) fn slot_key(slot: Slot) -> &'static str {
    if slot == Slot::Fader {
        key::GAIN
    } else {
        key::PAN
    }
}

impl ZonusApp {
    /// The control `slot` of `track` grabbed (`held`) or let go. Only a lane out of Read, and only
    /// while the transport rolls: touching a parked project would record a move nobody performed.
    /// Touch closes at the release; Latch and Write are closed by the transport.
    pub(crate) fn automation_touch(&mut self, track: Uuid, slot: Slot, held: bool) {
        self.automation_touch_key(track, slot_key(slot), held);
    }

    /// As `automation_touch`, for the lane of parameter key `k` (a send's level, say).
    pub(crate) fn automation_touch_key(&mut self, track: Uuid, k: &str, held: bool) {
        let p = &mut self.session.project;
        let lane = p.find_automation_lane(track, k);
        if lane.is_nil() || p.automation_mode(lane) == AutoMode::Read {
            return;
        }
        let changed = if held {
            if !self.audio.transport().is_playing() {
                return;
            }
            p.begin_automation_write(lane)
        } else {
            p.is_writing_automation(lane)
                && p.automation_mode(lane) == AutoMode::Touch
                && p.end_automation_write(lane)
        };
        if changed {
            self.lanes_changed();
        }
    }

    /// A live value of a held control, as the open pass's sample at the playhead.
    pub(crate) fn automation_sample(&mut self, track: Uuid, slot: Slot, value: f32) {
        self.automation_sample_key(track, slot_key(slot), value);
    }

    /// As `automation_sample`, for the lane of parameter key `k`.
    pub(crate) fn automation_sample_key(&mut self, track: Uuid, k: &str, value: f32) {
        let p = &mut self.session.project;
        let lane = p.find_automation_lane(track, k);
        if !lane.is_nil() && p.is_writing_automation(lane) {
            let pos = self.audio.transport().position();
            p.write_automation_value(lane, pos, f64::from(value));
        }
    }

    /// Once a frame: Latch's and Write's hand, reading the controls as they are heard. Stopping
    /// commits every open pass, which makes "roll, perform, stop" one undo step.
    pub(crate) fn pump_automation_writes(&mut self, ui: &mut Ui) {
        let t = self.audio.transport();
        let (pos, rolling) = (t.position(), t.is_playing());
        if !rolling && self.session.project.open_write_lanes().is_empty() {
            return;
        }
        // A lane a controller writes records what its knob did, in every mode, Touch ending when
        // it goes quiet (C++ `pumpCcWrittenLane`, from the same frame pump).
        let by_knob = (self.audio.handle).pump_cc_writes(&mut self.session.project, pos, rolling);
        let handle = &self.audio.handle;
        let live = |owner: Uuid, k: &str| {
            let p = handle.track_params(owner)?;
            Some(match k {
                _ if k == key::GAIN => f64::from(p.gain()),
                _ if k == key::PAN => f64::from(p.pan()),
                _ if k == key::WIDTH => f64::from(p.width()),
                _ if k == key::MUTED => f64::from(u8::from(p.is_muted())),
                _ => return None,
            })
        };
        if self
            .session
            .project
            .pump_automation_writes(pos, rolling, &live)
            | by_knob
        {
            self.lanes_changed();
            self.refresh_arrangement(ui);
        } else if !self.session.project.open_write_lanes().is_empty() {
            // The passes grew: what is being performed, drawn as it is performed.
            self.show_envelopes(ui);
        }
    }

    /// The envelope bands alone shown again, as the lanes stand.
    fn show_envelopes(&mut self, ui: &mut Ui) {
        let (envelopes, blocks) = (self.arrangement).envelopes(&self.session.project, &self.view);
        if let Some(panel) = self.main_arrangement() {
            panel.show_envelopes(ui, envelopes, blocks);
        }
    }

    /// The envelopes in force changed: the engine plays from what it was built with.
    fn lanes_changed(&mut self) {
        if let Err(e) = self.adopt_engine() {
            eprintln!("zonus: {e}");
        }
    }
}
