//! A lane's own state (`ProjectAutomationRuntime.cpp`, the lane half): on or off, the controller
//! that writes it and its colour are UNDOABLE -- they change the project; its mode, whether it is
//! shown, where it is drawn and how tall are view state, saved and never undoable. "Absent" reads as
//! the default and so does VOID: undoing the first write of a key leaves it present and void.

use zonus_box::{Uuid, Value};

use super::Project;
use crate::automation_target::AutoMode;
use crate::schema::{key, types};

impl Project {
    fn lane_value(&self, lane: Uuid, k: &str) -> Option<Value> {
        self.graph.get_box(lane).map(|b| b.get(k))
    }

    fn set_on_lane(&mut self, lane: Uuid, k: &str, v: Value, view: bool) {
        if !self.is_lane(lane) {
            return;
        }
        if view {
            self.graph.set_view_property(lane, k, v);
        } else {
            self.graph.begin_transaction();
            self.graph.set(lane, k, v);
            self.graph.commit_transaction();
        }
    }

    pub fn is_automation_enabled(&self, lane: Uuid) -> bool {
        self.lane_value(lane, key::AUTO_ENABLED)
            .is_some_and(|v| v.is_void() || v.to_bool())
    }

    /// Whether lane `lane`'s envelope drives its target now: switched on, no write pass open on it
    /// (the pass takes the wheel), and a curve to play.
    pub fn automation_lane_in_force(&self, lane: Uuid) -> bool {
        self.is_automation_enabled(lane)
            && !self.is_writing_automation(lane)
            && !self.automation_curve(lane).is_empty()
    }

    /// Undoable: switching an envelope off changes what is heard.
    pub fn set_automation_enabled(&mut self, lane: Uuid, enabled: bool) {
        self.set_on_lane(lane, key::AUTO_ENABLED, enabled.into(), false);
    }

    /// The controller that writes this lane, or -1.
    pub fn automation_source_cc(&self, lane: Uuid) -> i32 {
        match self.lane_value(lane, key::AUTO_SOURCE_CC) {
            Some(v) if !v.is_void() => Some(v.to_int())
                .filter(|cc| (0..=127).contains(cc))
                .unwrap_or(-1),
            _ => -1,
        }
    }

    /// Undoable; anything outside 0..=127 clears it (stored void, as C++ does).
    pub fn set_automation_source_cc(&mut self, lane: Uuid, controller: i32) {
        let v = if (0..=127).contains(&controller) {
            Value::from(controller)
        } else {
            Value::Void
        };
        self.set_on_lane(lane, key::AUTO_SOURCE_CC, v, false);
    }

    /// Packed ARGB; 0 = inherit.
    pub fn automation_colour(&self, lane: Uuid) -> u32 {
        self.lane_value(lane, key::COLOUR)
            .map_or(0, |v| crate::schema::colour_argb(&v))
    }

    /// Undoable: a colour is a decision about the project.
    pub fn set_automation_colour(&mut self, lane: Uuid, argb: u32) {
        self.set_on_lane(lane, key::COLOUR, (argb as i32).into(), false);
    }

    pub fn automation_mode(&self, lane: Uuid) -> AutoMode {
        match self.lane_value(lane, key::AUTO_MODE) {
            Some(v) if !v.is_void() => AutoMode::from_stored(v.to_int()),
            _ => AutoMode::Read,
        }
    }

    /// View state: arming a lane is not an edit to the music. (A lane a controller plays also hands
    /// the engine its mode; that is the runtime's, P2.)
    pub fn set_automation_mode(&mut self, lane: Uuid, mode: AutoMode) {
        self.set_on_lane(lane, key::AUTO_MODE, (mode as i32).into(), true);
    }

    pub fn is_automation_lane_shown(&self, lane: Uuid) -> bool {
        self.lane_value(lane, key::VIEW_LANE_VISIBLE)
            .is_some_and(|v| v.is_void() || v.to_bool())
    }

    pub fn set_automation_lane_shown(&mut self, lane: Uuid, shown: bool) {
        self.set_on_lane(lane, key::VIEW_LANE_VISIBLE, shown.into(), true);
    }

    /// Drawn over the track's clips rather than in a lane of its own.
    pub fn is_automation_lane_in_track(&self, lane: Uuid) -> bool {
        self.lane_value(lane, key::VIEW_LANE_IN_TRACK)
            .is_some_and(|v| !v.is_void() && v.to_bool())
    }

    pub fn set_automation_lane_in_track(&mut self, lane: Uuid, in_track: bool) {
        self.set_on_lane(lane, key::VIEW_LANE_IN_TRACK, in_track.into(), true);
    }

    /// Every envelope drawn over clips back into a lane of its own; how many moved.
    pub fn move_all_automation_lanes_to_own_lanes(&mut self) -> i32 {
        let lanes: Vec<Uuid> = self
            .tracks()
            .into_iter()
            .flat_map(|t| self.track_automation_lanes(t))
            .filter(|l| self.is_automation_lane_in_track(*l))
            .collect();
        for l in &lanes {
            self.set_automation_lane_in_track(*l, false);
        }
        lanes.len() as i32
    }

    /// 0 = the application's default.
    pub fn automation_lane_height(&self, lane: Uuid) -> i32 {
        self.lane_value(lane, key::VIEW_LANE_H)
            .map_or(0, |v| if v.is_void() { 0 } else { v.to_int() })
    }

    pub fn set_automation_lane_height(&mut self, lane: Uuid, px: i32) {
        self.set_on_lane(lane, key::VIEW_LANE_H, px.into(), true);
    }

    /// Every SHOWN lane of the given tracks (none: every track) taller or shorter by `delta_px`,
    /// clamped; collected first, applied second. How many changed.
    pub fn nudge_automation_lane_heights(
        &mut self,
        tracks: &[Uuid],
        delta_px: i32,
        min_px: i32,
        max_px: i32,
        default_px: i32,
    ) -> i32 {
        let plan: Vec<(Uuid, i32)> = self
            .tracks()
            .into_iter()
            .filter(|t| tracks.is_empty() || tracks.contains(t))
            .flat_map(|t| self.track_automation_lanes(t))
            .filter(|l| self.is_automation_lane_shown(*l))
            .filter_map(|l| {
                let h = self.automation_lane_height(l);
                let current = if h > 0 { h } else { default_px };
                let wanted = (current + delta_px).max(min_px).min(max_px);
                (wanted != current).then_some((l, wanted))
            })
            .collect();
        for &(l, h) in &plan {
            self.set_automation_lane_height(l, h);
        }
        plan.len() as i32
    }

    /// The envelope is already in the audio of a frozen track (`isAutomationBakedIn`): the capture
    /// is taken just before the fader, so a lane on anything inside the chain -- a device's
    /// parameter or mix, a tree's return -- changes nothing until the track is unfrozen, while the
    /// fader, pan, width, mute and sends are downstream of it and still apply.
    pub fn is_automation_baked_in(&self, lane: Uuid) -> bool {
        let owner = self.automation_owner_of(lane);
        let in_chain = self
            .graph
            .get_box(owner)
            .is_some_and(|b| b.box_type() == types::DEVICE || b.box_type() == types::FX_TREE);
        in_chain
            && self
                .track_box(self.automation_owner_of_track(lane))
                .is_some_and(|t| t.get(key::FROZEN).to_bool())
    }

    /// A controller's envelope on a track with nowhere to send it (`isAutomationUnrouted`): no MIDI
    /// output named and no running device in its chains taking MIDI. Only a controller can be
    /// unrouted -- every other target is part of the track. The output counts when its port
    /// resolved on this machine (`Track::hasMidiDestination`): the app reports the open ports.
    pub fn is_automation_unrouted(&self, lane: Uuid) -> bool {
        if crate::automation_target::parse_cc(&self.automation_key(lane)) < 0 {
            return false;
        }
        let track = self.automation_owner_of_track(lane);
        if track.is_nil() {
            return false;
        }
        let port = self.track_midi_output(track);
        if !port.is_empty() && self.is_midi_output_open(&port) {
            return false;
        }
        let Some(rt) = self.device_runtime.as_ref() else {
            return false; // nothing known about the chain: not said to be unrouted
        };
        let takes_midi = self
            .fx_tree_ids(track)
            .into_iter()
            .flat_map(|tree| self.chain_order_in_tree(tree))
            .filter_map(|d| self.graph.get_box(d))
            .any(|b| {
                rt.running(b) == Some(false) && rt.processor(b).is_some_and(|f| f.accepts_midi)
            });
        !takes_midi
    }

    /// An envelope is driving this control right now: a lane, on, in Read, with points, and no
    /// pass open on it. The write modes are excluded: there the hand is the truth.
    pub fn is_automation_reading_now(&self, owner: Uuid, auto_key: &str) -> bool {
        let lane = self.find_automation_lane(owner, auto_key);
        !lane.is_nil()
            && self.is_automation_enabled(lane)
            && !self.is_writing_automation(lane)
            && self.automation_mode(lane) == AutoMode::Read
            && !self.automation_points(lane).is_empty()
    }

    /// What a device is called (C++ `getDeviceDisplayName`): a hosted plug-in by the name its box
    /// carries, written when it was added; a built-in device, whose box carries only its registry
    /// id, by its running processor ("Amp", "Cab") -- else a column of bare "Mix" lanes says nothing
    /// of whose they are; its id when it is not running. Empty for a box that is not a device.
    pub fn device_display_name(&self, device: Uuid) -> String {
        let Some(b) = self
            .graph
            .get_box(device)
            .filter(|b| b.box_type() == types::DEVICE)
        else {
            return String::new();
        };
        let on_box = b.get(key::NAME).to_text();
        if !on_box.is_empty() {
            return on_box;
        }
        (self.device_runtime.as_ref())
            .and_then(|rt| rt.processor(b))
            .map(|f| f.name)
            .filter(|n| !n.is_empty())
            .unwrap_or_else(|| b.get(key::DEVICE_ID).to_text())
    }

    /// A device parameter's own display name, as the running device calls it ("Cutoff" for
    /// `cutoff`); `None` when the device is not running or has no such parameter.
    pub fn device_param_name(&self, device: Uuid, param: &str) -> Option<String> {
        let b = self
            .graph
            .get_box(device)
            .filter(|b| b.box_type() == types::DEVICE)?;
        self.device_runtime.as_ref()?.param_name(b, param)
    }
}
