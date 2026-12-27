//! The Tempo Map panel in the app (C++ `TempoMapTable`): its rows from the project, its selection
//! shared with the tempo lane, a row's activation opening that point's editor, a click on a row's
//! Type or × flipping or removing its point, and its verbs as one undo step each.

use zonus_app_core::tempo_table::{self as tt, TableVerb};
use zonus_app_ui::tempo_table_view::TempoTableEvent;
use zonus_ui::Ui;

use super::ZonusApp;

impl ZonusApp {
    /// The panel, in every view that has it, as the project and the selection are now.
    pub(crate) fn show_tempo_table(&self, ui: &mut Ui) {
        let rows = tt::rows(&self.session.project);
        let mut selected: Vec<usize> = self
            .view
            .selected_tempo_points()
            .iter()
            .map(|&i| i as usize)
            .collect();
        // The table keeps its selection in order.
        selected.sort_unstable();
        for (_, v) in &self.views {
            if let Some(t) = &v.tempo_table {
                t.show(ui, rows.clone(), &selected, |verb| {
                    tt::enabled(&self.view, verb)
                });
            }
        }
    }

    /// What the panel reported.
    pub(crate) fn tempo_table_event(&mut self, ui: &mut Ui, e: TempoTableEvent) {
        match e {
            TempoTableEvent::Selected(rows) => {
                let indices: Vec<i32> = rows.iter().map(|&i| i as i32).collect();
                self.view.select_tempo_points(indices);
                self.show_arrangement(ui);
            }
            TempoTableEvent::Activated(i) => {
                let Some(table) = self
                    .views
                    .iter()
                    .find_map(|(_, v)| v.tempo_table.as_ref().map(|t| t.table))
                else {
                    return;
                };
                let Some(r) = ui.rect(table) else {
                    return;
                };
                // Beside the row: a row is 24 px under a 24 px header.
                let at = zonus_ui::Rect::new(r.x + 120.0, r.y + 24.0 * (i as f32 + 1.5), 1.0, 1.0);
                self.open_tempo_point_editor_at(ui, table, at, i);
            }
            TempoTableEvent::CellClicked { row, column } => {
                let p = &mut self.session.project;
                if tt::cell_clicked(p, &mut self.view, row, column) {
                    self.after_tempo_edit(ui);
                }
            }
            TempoTableEvent::Verb(verb) => {
                let p = &mut self.session.project;
                if tt::perform(p, &mut self.view, verb) {
                    self.after_tempo_edit(ui);
                } else if verb != TableVerb::Add {
                    self.show_arrangement(ui);
                }
            }
        }
    }
}
