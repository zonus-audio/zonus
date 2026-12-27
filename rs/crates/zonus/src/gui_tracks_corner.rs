//! The corner above the header column (C++ `ArrangementPanel`'s hidden-tracks control and layout
//! menu): the arrangement's track layout named there, its menu on a right-click, a layout's name
//! typed over the caption, and the hidden tracks peeked at.

use zonus_app_core::track_layout_menu::{self as tlm, Choice};
use zonus_app_core::tracks_corner;
use zonus_model::track_layouts::Scope;
use zonus_ui::Ui;

use super::ZonusApp;
use super::clips::NameTarget;

impl ZonusApp {
    /// What the corner shows, again.
    pub(crate) fn show_corner(&mut self, ui: &mut Ui) {
        let corner = tracks_corner::corner(&self.session.project, &self.view);
        if let Some(panel) = self.main_arrangement() {
            panel.set_corner(ui, corner);
        }
    }

    /// A right-click in the corner: the layout menu there.
    pub(crate) fn corner_context(&mut self, ui: &mut Ui, x: f32, y: f32) {
        let rows = tracks_corner::layout_menu(&self.session.project);
        if let Some(panel) = self.main_arrangement() {
            panel.show_corner_menu(ui, &rows, x, y);
        }
    }

    /// A choice from the layout menu: a layout shown, saved over or deleted; or a name to type.
    pub(crate) fn corner_menu(&mut self, ui: &mut Ui, id: u32) {
        match tracks_corner::perform(&mut self.session.project, id) {
            Choice::Done => self.refresh_arrangement(ui),
            Choice::New(name) => self.open_layout_caption(ui, true, &name),
            Choice::Rename(name) => self.open_layout_caption(ui, false, &name),
            Choice::Nothing => {}
        }
    }

    /// The hidden-tracks control: peeked at, or put away again.
    pub(crate) fn corner_peek(&mut self, ui: &mut Ui) {
        if tracks_corner::toggle_peek(&self.session.project, &mut self.view) {
            self.store_hidden_tracks();
            self.refresh_arrangement(ui);
        }
    }

    /// The field over the corner's caption: a new layout's name (`new`), or the active one's.
    fn open_layout_caption(&mut self, ui: &mut Ui, new: bool, text: &str) {
        self.begin_naming(NameTarget::Layout { new });
        if let Some(panel) = self.main_arrangement() {
            panel.open_corner_name(ui, text);
        }
    }

    /// A layout's name typed in the corner: a new layout captured and shown, or the active one
    /// renamed. Refused (and nothing happens) when empty or another layout's.
    pub(crate) fn corner_named(&mut self, ui: &mut Ui, new: bool, text: &str) {
        let p = &mut self.session.project;
        if new {
            tlm::save_new(p, Scope::Arrangement, text);
        } else {
            let from = p.active_track_layout_name(Scope::Arrangement);
            tlm::rename(p, Scope::Arrangement, &from, text);
        }
        self.refresh_arrangement(ui);
    }
}
