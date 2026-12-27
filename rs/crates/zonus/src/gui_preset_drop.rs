//! A preset from the browser dropped on the track headers (C++ `TrackHeaderColumn::itemDropped`
//! for a preset, preset-browser-design §6): in the air, the track it would land on is outlined --
//! or, for a track template, the line between tracks where it would go, as a moved track's; dropped,
//! the preset goes to that track (a chain replaces its chain, or appends with the append role held;
//! a device preset is inserted) or the template's tracks into that gap. What a drop does is lane
//! G's `preset_actions`, the mixer's too (`gui_mixer_presets.rs`).

use zonus_app_core::keymap_defaults::role;
use zonus_app_core::preset_actions::{
    PresetDropPoint, perform_preset_action, preset_action_for_drop,
};
use zonus_app_core::track_drop;
use zonus_box::Uuid;
use zonus_ui::Ui;

use super::ZonusApp;

impl ZonusApp {
    /// The track a preset at header-column y would land on.
    fn preset_track_at(&self, y: f32) -> Option<Uuid> {
        let a = &self.arrangement;
        a.lane_at(y).map(|l| a.rows.tracks[l.index].id)
    }

    /// The gap and depth a track template at header-column (x, y) would go into.
    fn template_slot_at(&self, x: f32, y: f32) -> (usize, usize) {
        let a = &self.arrangement;
        let cy = (a.scroll_y + f64::from(y)).round() as i32;
        track_drop::drop_slot_and_depth(&a.rows, a.lanes(), f64::from(x), cy, Uuid::nil())
    }

    /// A preset over the headers at (x, y) (`template`: a track template), or gone (None).
    pub(crate) fn header_preset_over(&mut self, ui: &mut Ui, at: Option<(f32, f32, bool)>) {
        let (hover, gap) = match at {
            Some((x, y, true)) => (None, Some(self.template_slot_at(x, y))),
            Some((_, y, false)) => (self.preset_track_at(y), None),
            None => (None, None),
        };
        if (hover, gap) != (self.arrangement.preset_hover, self.arrangement.drop) {
            self.arrangement.preset_hover = hover;
            self.arrangement.drop = gap;
            self.show_arrangement(ui);
        }
    }

    /// A preset dropped on the headers at (x, y).
    pub(crate) fn header_preset_drop(&mut self, ui: &mut Ui, x: f32, y: f32) {
        self.arrangement.preset_hover = None;
        self.arrangement.drop = None;
        let dropped = (self.main_arrangement()).and_then(|panel| panel.take_header_preset(ui));
        let Some(drag) = dropped else {
            return self.show_arrangement(ui);
        };
        let mods = zonus_app_ui::convert::mods(&ui.modifiers());
        let mut drop = PresetDropPoint {
            append: self.held(mods).is(role::PRESET_APPEND),
            ..PresetDropPoint::default()
        };
        if drag.is_track_template() {
            // Before the track the line is drawn above, in the project's order; past the last, the
            // end; into the folder its depth names.
            let (slot, depth) = self.template_slot_at(x, y);
            let a = &self.arrangement;
            let before = a.lanes().get(slot).map(|l| a.rows.tracks[l.index].id);
            let tracks = self.session.project.tracks();
            drop.position = true;
            drop.index = before
                .and_then(|b| tracks.iter().position(|t| *t == b))
                .map_or(-1, |i| i as i64);
            drop.parent = track_drop::parent_for_drop(&a.rows, a.lanes(), slot, depth, Uuid::nil());
        } else {
            let Some(track) = self.preset_track_at(y) else {
                return self.show_arrangement(ui);
            };
            drop.track = track;
        }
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
