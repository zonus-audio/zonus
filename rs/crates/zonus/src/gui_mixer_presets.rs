//! A preset from the browser dropped on the mixer (C++ `MixerViewCable`'s preset drop and
//! `MainComponent`'s `onPresetDropped`): the strip under it is outlined while it is in the air;
//! dropped on one, the preset goes to that track -- a chain replaces its chain, or appends with the
//! append role held, a device preset is inserted, a track template goes after it. A track template
//! dropped off the strips goes at the end. What a drop does is lane G's `preset_actions`.

use zonus_app_core::keymap_defaults::role;
use zonus_app_core::preset_actions::{
    PresetDropPoint, perform_preset_action, preset_action_for_drop,
};
use zonus_box::Uuid;
use zonus_ui::Ui;

use super::ZonusApp;

impl ZonusApp {
    /// A preset over the strips at `at`, or gone from them: the strip it would land on outlined.
    pub(crate) fn mixer_preset_over(&mut self, ui: &mut Ui, at: Option<(f32, f32)>) {
        let hover = at.and_then(|(x, y)| self.mixer.strip_track_at(x as i32, y as i32));
        if hover != self.mixer.preset_hover {
            self.mixer.preset_hover = hover;
            self.show_mixer(ui);
        }
    }

    /// A preset dropped at (x, y).
    pub(crate) fn mixer_preset_drop(&mut self, ui: &mut Ui, x: f32, y: f32) {
        self.mixer.preset_hover = None;
        let dropped = self
            .main_view()
            .and_then(|i| self.views[i].1.mixer.as_ref())
            .and_then(|panel| panel.take_dropped(ui));
        let Some(drag) = dropped else {
            self.show_mixer(ui);
            return;
        };
        let target = self.mixer.strip_track_at(x as i32, y as i32);
        // A track template needs no strip: after the one it is on, else at the end.
        if target.is_none() && !drag.is_track_template() {
            self.show_mixer(ui);
            return;
        }
        let mods = zonus_app_ui::convert::mods(&ui.modifiers());
        let mut drop = PresetDropPoint {
            track: target.unwrap_or(Uuid::nil()),
            append: self.held(mods).is(role::PRESET_APPEND),
            ..PresetDropPoint::default()
        };
        let p = &mut self.session.project;
        let action = preset_action_for_drop(p, &drag.entry, &mut drop, &[]);
        let done = perform_preset_action(p, &drag.entry, &action, drop.track, drop.insert());
        if let Some(inserted) = done.inserted.clone() {
            self.note_template_insert(&drag.entry.name, inserted);
        }
        if let Err(e) = self.adopt_engine() {
            eprintln!("zonus: {e}");
        }
        self.refresh_arrangement(ui);
        if !done.said.is_empty() {
            self.status(ui, &done.said);
        }
    }
}
