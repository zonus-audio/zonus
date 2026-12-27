//! The tempo and marker lanes' right-click menus (`timeline_menus`): opened where the click was,
//! and the choice applied -- a tempo edit takes the engine the map again, a marker loop sets the
//! transport's loop and keeps it in the project.

use zonus_app_core::point_lane::{self as pl, Action, ClickMods};
use zonus_app_core::timeline_menus::{self as tm, MarkerOutcome};
use zonus_ui::Ui;

use super::ZonusApp;

impl ZonusApp {
    /// A right-click on the tempo lane: a point not in the selection is selected first, then the
    /// lane's menu on the selection.
    pub(crate) fn tempo_context(&mut self, ui: &mut Ui, x: f32, y: f32) {
        let h = self.tempo_height();
        let hit = self
            .arrangement
            .tempo_point_at(&self.session.project, &self.view, x, y, h);
        let selected = hit.is_some_and(|i| self.view.is_tempo_point_selected(i as i32));
        let mods = ClickMods {
            popup: true,
            ..Default::default()
        };
        let what = pl::classify_click(
            hit,
            mods,
            self.view.selected_tempo_points().len(),
            selected,
            true,
        );
        // A point's own right-click opens its editor (C++ `openPointEditor`); elsewhere the lane's
        // menu.
        if what.action == Action::PointMenu
            && let Some(i) = hit
        {
            if what.select_before_menu {
                self.view.select_tempo_point(i as i32);
                self.show_arrangement(ui);
            }
            return self.open_tempo_point_editor(ui, i, x, y);
        }
        let rows = tm::tempo_menu(&self.view);
        self.timeline_menu = Some(None);
        self.show_arrangement(ui);
        if let Some(panel) = self.main_arrangement() {
            panel.show_tempo_menu(ui, &rows, x, y);
        }
    }

    /// A right-click on the marker lane: a marker's menu (selecting it first), or the lane's.
    pub(crate) fn marker_context(&mut self, ui: &mut Ui, x: f32) {
        let hit = self
            .arrangement
            .marker_at(&self.session.project, &self.view, x)
            .map(|(i, _)| i);
        if let Some(i) = hit
            && !self.view.is_marker_selected(i)
        {
            self.view.select_marker(i);
        }
        let rows = tm::marker_menu(&self.session.project, hit);
        self.timeline_menu = Some(Some((hit, x)));
        self.show_arrangement(ui);
        if let Some(m) = self.main_arrangement().and_then(|p| p.markers) {
            self.remember_menu_at(ui, m, x, 8.0);
        }
        if let Some(panel) = self.main_arrangement() {
            panel.show_marker_menu(ui, &rows, x);
        }
    }

    /// A choice from the tempo or marker lane's menu.
    pub(crate) fn timeline_menu(&mut self, ui: &mut Ui, id: u32) {
        if let Some(bar) = self.ruler_menu_bar.take() {
            return self.ruler_meter_choice(ui, bar, id);
        }
        match self.timeline_menu.take() {
            Some(None) => {
                let playhead = self.audio.transport().position();
                let p = &mut self.session.project;
                if tm::perform_tempo(p, &mut self.view, id, playhead) {
                    self.after_tempo_edit(ui);
                }
            }
            Some(Some((Some(i), _))) if id == tm::MARKER_COLOUR_CUSTOM => {
                self.open_colour(ui, zonus_app_core::colour_pick::ColourTarget::Marker(i));
            }
            Some(Some((index, x))) => {
                let p = &mut self.session.project;
                match tm::perform_marker(&self.arrangement, p, &mut self.view, index, x, id) {
                    MarkerOutcome::Edited => self.refresh_arrangement(ui),
                    MarkerOutcome::Rename(i) => self.open_marker_name(ui, i),
                    MarkerOutcome::Loop(start, end) => {
                        let t = self.audio.transport();
                        t.set_loop(start, end);
                        t.set_loop_enabled(true);
                        self.session.store_regions(t);
                        self.show_arrangement(ui);
                    }
                    MarkerOutcome::Nothing => {}
                }
            }
            None => {}
        }
    }
}

impl ZonusApp {
    /// Tempo point `index`'s editor at the lane's point (x, y), where it was right-clicked.
    fn open_tempo_point_editor(&mut self, ui: &mut Ui, index: usize, x: f32, y: f32) {
        let Some(lane) = self.main_arrangement().map(|p| p.tempo) else {
            return;
        };
        let Some(r) = ui.rect(lane) else {
            return;
        };
        let at = zonus_ui::Rect::new(r.x + x, r.y + y, 1.0, 1.0);
        self.open_tempo_point_editor_at(ui, lane, at, index);
    }

    /// Tempo point `index`'s editor, owned by `owner`, at `at` (window coordinates).
    pub(crate) fn open_tempo_point_editor_at(
        &mut self,
        ui: &mut Ui,
        owner: zonus_ui::WidgetId,
        at: zonus_ui::Rect,
        index: usize,
    ) {
        let Some(form) = zonus_app_core::tempo_point_edit::form(&self.session.project, index)
        else {
            return;
        };
        let popup = zonus_app_ui::tempo_point_popup::TempoPointPopup::new(form);
        ui.open_popup(owner, popup, at, zonus_ui::Placement::At);
    }

    /// The editor's Apply: the point moved, retimed and of its kind, as one undo step.
    pub(crate) fn tempo_point_applied(
        &mut self,
        ui: &mut Ui,
        a: zonus_app_ui::tempo_point_popup::TempoPointAction,
    ) {
        let p = &mut self.session.project;
        if zonus_app_core::tempo_point_edit::apply(
            p,
            a.index,
            a.position.as_deref(),
            &a.bpm,
            a.jump,
        ) {
            self.after_tempo_edit(ui);
        }
    }
}
