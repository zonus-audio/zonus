//! The numbers beside a header's pan and fader, typed in place, and the header column's width
//! dragged at its edge (`header_values.rs`, `header_width.rs`).

use zonus_app_core::header_menu as hm;
use zonus_app_core::header_values as hv;
use zonus_app_core::header_width as hw;
use zonus_app_core::menu_rows::{MenuRow, item_if};
use zonus_app_core::track_slots::Slot;
use zonus_box::Uuid;
use zonus_ui::Ui;

use super::ZonusApp;
use super::clips::NameTarget;

/// How far a press on a number may stray and still be a click.
const SLACK: f32 = 4.0;

/// A press on a number, until the release: a click types it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct ValuePress {
    pub track: Uuid,
    pub value: Slot,
    pub at: (f32, f32),
}

impl ZonusApp {
    /// The pointer moved with a number pressed: past the slack it is no click.
    pub(super) fn header_value_drag(&mut self, x: f32, y: f32) {
        if let Some(p) = self.header_value
            && (x - p.at.0).hypot(y - p.at.1) >= SLACK
        {
            self.header_value = None;
        }
    }

    /// Opens the field over `track`'s `value`, holding what it reads now. Not while an envelope
    /// plays it: what was typed would not be heard, and the status bar says so.
    pub(crate) fn open_header_value(&mut self, ui: &mut Ui, track: Uuid, value: Slot) {
        if hv::is_read(&self.session.project, track, value) {
            let what = if value == Slot::PanValue {
                "pan"
            } else {
                "volume"
            };
            self.status(ui, &format!("The track's {what} follows its envelope"));
            return;
        }
        // Scroll first, then measure, as for a name: Tab can reach a track off screen.
        if let Some(area) = self.arrangement.value_rect(track, value)
            && self.arrangement.reveal(&self.view, area, false, true)
        {
            self.show_arrangement(ui);
        }
        let Some(rect) = self.arrangement.value_rect(track, value) else {
            return;
        };
        let rows = &self.arrangement.rows;
        let Some(text) = (rows.find(track)).map(|i| hv::label(&rows.tracks[i].state, value)) else {
            return;
        };
        self.begin_naming(NameTarget::TrackValue(track, value));
        if let Some(panel) = self.main_arrangement() {
            panel.open_track_name(ui, rect, &text);
        }
    }

    /// The number typed.
    pub(super) fn header_value_typed(&mut self, ui: &mut Ui, track: Uuid, value: Slot, text: &str) {
        let rows = &self.arrangement.rows;
        let Some(state) = rows.find(track).map(|i| rows.tracks[i].state) else {
            return;
        };
        if hv::commit(&mut self.session.project, track, &state, value, text) {
            self.after_track_edit(ui);
        }
    }

    /// What a right-click at the header column's (x, y) offers before the track's menu: the value
    /// of the control under it, typed. The way there where the column is too narrow for the number.
    pub(super) fn header_value_rows(&self, x: f32, y: f32) -> Vec<MenuRow> {
        let Some((track, slot, _)) = self.arrangement.slot_at(x, y) else {
            return Vec::new();
        };
        let Some(value) = hv::value_of(slot) else {
            return Vec::new();
        };
        let (id, label) = if value == Slot::PanValue {
            (hm::SET_PAN, "Set Pan...")
        } else {
            (hm::SET_VOLUME, "Set Volume...")
        };
        let free = !hv::is_read(&self.session.project, track, value);
        vec![item_if(id, label, free), MenuRow::Separator]
    }

    /// The column's edge pressed: a drag, or on a double click the default width again.
    pub(super) fn column_press(&mut self, ui: &mut Ui, x: f32, clicks: u8) {
        if clicks >= 2 {
            self.column_resize = None;
            self.set_header_width(ui, hw::DEFAULT);
            self.store_view_settings();
            return;
        }
        self.column_resize = Some(hw::Resize {
            start_x: x,
            start_width: self.arrangement.header_width(),
        });
    }

    pub(super) fn column_drag(&mut self, ui: &mut Ui, x: f32) {
        if let Some(r) = self.column_resize {
            self.set_header_width(ui, r.width_at(x));
        }
    }

    /// The edge let go: the width is kept for the next start, once per drag.
    pub(super) fn column_release(&mut self) {
        if let Some(r) = self.column_resize.take()
            && r.start_width != self.arrangement.header_width()
        {
            self.store_view_settings();
        }
    }

    fn set_header_width(&mut self, ui: &mut Ui, width: i32) {
        if width == self.arrangement.header_width() {
            return;
        }
        self.model.settings.track_header_width = width;
        self.arrangement.set_header_width(width);
        if let Some(panel) = self.main_arrangement() {
            panel.set_header_width(ui, width as f32);
        }
        self.show_arrangement(ui);
    }
}
