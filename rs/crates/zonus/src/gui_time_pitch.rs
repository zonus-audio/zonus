//! Time & Pitch in the app (C++ `ArrangementView`'s `*OnSelection` verbs and its clip-value
//! fields): the commands on the selected clip, a number typed in a field over the clip's header,
//! and a refusal said in an alert. What each does is `time_pitch`'s and the model's.

use zonus_app_core::arrangement_naming::{self as naming, Kind};
use zonus_app_core::commands::CommandId;
use zonus_app_core::keymap_defaults::role;
use zonus_app_core::keys::Mods;
use zonus_app_core::time_pitch::{self, Outcome};
use zonus_app_core::warp_edit::{self, WarpDrag};
use zonus_box::Uuid;
use zonus_ui::Ui;
use zonus_ui_winit::{Alert, AlertLevel};

use super::clips::NameTarget;
use super::{Host, ZonusApp};

/// How near the playhead a warp marker counts as under it: the few pixels that make one
/// grabbable (C++ `warpMarkerNearTimeline`'s `grabPx`).
const GRAB_PX: f64 = 5.0;

impl ZonusApp {
    /// `GRAB_PX` in samples at the view's zoom.
    pub(crate) fn warp_tolerance(&self) -> i64 {
        let per_second = self.arrangement.x_of_seconds(&self.view, 1.0)
            - self.arrangement.x_of_seconds(&self.view, 0.0);
        let rate = self.session.project.time_conv().rate();
        ((GRAB_PX / per_second.max(1.0e-9)) * rate).round().max(1.0) as i64
    }

    /// For the at-mouse verbs: the clip under the pointer a warp marker would go on (a take in a
    /// fold, else an audio clip), and the timeline position there.
    pub(crate) fn warp_under_mouse(&self) -> (Option<Uuid>, Option<i64>) {
        let p = &self.session.project;
        let mouse = (self.mouse_x).zip(self.arrangement.mouse_y);
        let clip = mouse.and_then(|(x, y)| self.arrangement.warpable_clip_at(p, &self.view, x, y));
        let at =
            zonus_app_core::at_cursor::mouse_sample(&self.arrangement, p, &self.view, self.mouse_x);
        (clip, at)
    }

    /// A Time & Pitch command; false for any other.
    pub(crate) fn time_pitch_command(&mut self, host: &mut dyn Host, id: CommandId) -> bool {
        let playhead = self.audio.transport().position();
        let tolerance = self.warp_tolerance();
        let (clip, at) = self.warp_under_mouse();
        let p = &mut self.session.project;
        let outcome = time_pitch::at_mouse(id, p, clip, at, tolerance)
            .or_else(|| time_pitch::perform(id, p, &self.view, playhead, tolerance));
        let Some(outcome) = outcome else {
            return false;
        };
        self.time_pitch_outcome(host.ui(), outcome);
        self.say_alert_due(host);
        self.show_title(host);
        true
    }

    /// A command chosen in the lanes' menu (an item that is no clip, envelope or comp item of its
    /// own): the empty lane's menu acts on its track, a Time & Pitch group item on the clips.
    pub(crate) fn lane_menu_command(&mut self, host: &mut dyn Host, id: CommandId) {
        // A Time & Pitch item that reaches every selected clip acts on the clip the
        // menu was opened over (C++ `forEachMenuClip`); the keys do not come here.
        if let Some(hit) = self
            .menu_hit
            .take_if(|_| zonus_app_core::time_pitch::is_group_item(id))
        {
            self.time_pitch_menu_item(host, id, hit.id);
            return;
        }
        // The empty lane's menu acts on its track.
        self.menu_hit = None;
        if let Some(t) = self.lane_menu_track.take() {
            self.view.select_track(Some(t));
        }
        self.command(host, id);
    }

    /// Group item `id` of the clip menu opened over `clicked`: every selected clip, one undo step
    /// (C++ `forEachMenuClip`). A greyed command still runs from here: the menu greyed it itself.
    pub(crate) fn time_pitch_menu_item(
        &mut self,
        host: &mut dyn Host,
        id: CommandId,
        clicked: Uuid,
    ) {
        let outcome = time_pitch::perform_menu(id, &mut self.session.project, &self.view, clicked);
        if let Some(outcome) = outcome {
            self.time_pitch_outcome(host.ui(), outcome);
            self.say_alert_due(host);
            self.show_title(host);
        }
    }

    /// The refusal waiting to be said, in the app's dialog.
    pub(crate) fn say_alert_due(&mut self, host: &mut dyn Host) {
        if let (Some(alert), Some(w)) = (self.alert_due.take(), self.main_window()) {
            host.alert(w, &alert);
        }
    }

    pub(crate) fn time_pitch_outcome(&mut self, ui: &mut Ui, outcome: Outcome) {
        match outcome {
            Outcome::Edited => self.after_clip_edit(ui),
            Outcome::Field(kind, clip) => self.open_clip_value(ui, kind, clip),
            Outcome::Refused(title, why) => {
                self.alert_due = Some(Alert::new(AlertLevel::Info, title, why));
            }
            Outcome::EditedRefused(title, why) => {
                self.alert_due = Some(Alert::new(AlertLevel::Info, title, why));
                self.after_clip_edit(ui);
            }
            Outcome::Nothing => {}
        }
    }

    /// The field over clip `clip`'s header holding the number `kind` is, as it is now.
    pub(crate) fn open_clip_value(&mut self, ui: &mut Ui, kind: Kind, clip: Uuid) {
        let p = &self.session.project;
        let Some(rect) = self.arrangement.clip_name_rect(p, &self.view, clip) else {
            return;
        };
        let rate = self.audio.transport().sample_rate();
        let text = time_pitch::field_text(p, kind, clip, rate);
        self.begin_naming(NameTarget::Lanes(naming::Target {
            kind,
            id: clip,
            index: None,
        }));
        if let Some(panel) = self.main_arrangement() {
            panel.open_lanes_field(ui, rect, &text);
        }
    }

    /// The number typed into a clip-value field, done.
    pub(crate) fn clip_value_typed(&mut self, ui: &mut Ui, kind: Kind, clip: Uuid, text: &str) {
        let rate = self.audio.transport().sample_rate();
        let outcome = time_pitch::commit(&mut self.session.project, kind, clip, text, rate);
        self.time_pitch_outcome(ui, outcome);
    }
}

impl ZonusApp {
    /// A press in a clip's warp band (C++ `handleWarpToolClick`, the warp drag's press): ⇧ adds or
    /// removes a marker, a double click on one removes it, a press on one starts its drag. False
    /// off a band, or on a band away from any marker (the clip's own press then).
    pub(crate) fn warp_press(
        &mut self,
        ui: &mut Ui,
        x: f32,
        y: f32,
        clicks: u8,
        held: Mods,
    ) -> bool {
        let Some(target) = self.arrangement.warp_at(x, y) else {
            return false;
        };
        let tool = self.held(held).is(role::POINT_TOOL);
        let p = &mut self.session.project;
        if tool {
            if warp_edit::tool_click(&self.arrangement, p, &self.view, target, x) {
                self.after_clip_edit(ui);
            }
            return true;
        }
        if clicks >= 2 && warp_edit::double_click(p, target) {
            self.after_clip_edit(ui);
            return true;
        }
        let Some(drag) = WarpDrag::press(p, target) else {
            return false;
        };
        self.arrangement.warp_drag = Some(drag);
        self.show_arrangement(ui);
        true
    }

    /// A marker dragged to viewport x; ⌘ inverts the snap, as on every other drag.
    pub(crate) fn warp_drag_to(&mut self, ui: &mut Ui, x: f32, command: bool) -> bool {
        let Some(mut drag) = self.arrangement.warp_drag.take() else {
            return false;
        };
        let snap = self.view.is_snap_enabled() != command;
        let playhead = self.snap_playhead();
        let p = &self.session.project;
        drag.drag_to(&self.arrangement, p, &self.view, x, snap, playhead);
        self.arrangement.warp_drag = Some(drag);
        self.show_arrangement(ui);
        true
    }

    /// Let go of a marker: moved, one undo step.
    pub(crate) fn warp_release(&mut self, ui: &mut Ui) -> bool {
        let Some(drag) = self.arrangement.warp_drag.take() else {
            return false;
        };
        if drag.release(&mut self.session.project) {
            self.after_clip_edit(ui);
        } else {
            self.show_arrangement(ui);
        }
        true
    }
}
