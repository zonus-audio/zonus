//! The MIDI event list in the app (C++ `MidiEventListPanel` beside `MainComponent`): it follows the
//! arrangement's selected MIDI clip each time the arrangement is shown, as the piano roll does, so
//! the two never disagree about the clip; it reads the clip again when the document has changed;
//! and it carries out what its view reports -- a typed cell, Add, Insert Before / After, Delete --
//! each as one undo step, through `zonus_app_core::event_list_panel`.

use zonus_app_core::event_list_panel::EventListPanel;
use zonus_app_ui::event_list_view::EventListEvent;
use zonus_box::HistoryMark;
use zonus_ui::Ui;

use super::ZonusApp;

/// The list's state beside the document: the model, when it last read the document, and the row
/// its context menu was opened on.
pub(crate) struct ListState {
    pub(crate) list: EventListPanel,
    read_at: Option<HistoryMark>,
    pub(crate) menu_row: Option<usize>,
}

impl Default for ListState {
    fn default() -> Self {
        Self {
            list: EventListPanel::new(),
            read_at: None,
            menu_row: None,
        }
    }
}

impl ZonusApp {
    /// The list as the arrangement's selection and the document stand now.
    pub(crate) fn show_event_list(&mut self, ui: &mut Ui) {
        let Some(i) = self.main_view() else {
            return;
        };
        if self.views[i].1.event_list.is_none() {
            return;
        }
        let p = &self.session.project;
        let s = &mut self.event_list;
        let selected = zonus_app_core::click_fill::selected_midi_clips(p, &self.view);
        let mark = p.graph().history_mark();
        if !s.list.follow(p, &selected) && s.read_at != Some(mark) {
            // An edit made here, in the roll or in the arrangement, or an undo: read again.
            s.list.refresh(p);
        }
        s.read_at = Some(mark);
        let l = &s.list;
        let cells = l.cells();
        let editable = (0..cells.len())
            .map(|r| std::array::from_fn(|c| l.editable(r, c)))
            .collect();
        if let Some(panel) = self.views[i].1.event_list.as_ref() {
            panel.show(ui, &l.header(), cells, editable, &l.selection, l.add_type);
        }
    }

    /// The list's table has the focus: its keys are the `eventList` context's.
    pub(crate) fn event_list_focused(&self, ui: &Ui) -> bool {
        self.main_view()
            .and_then(|i| self.views[i].1.event_list.as_ref())
            .is_some_and(|l| l.focused(ui))
    }

    /// What the list reported.
    pub(crate) fn event_list_event(&mut self, ui: &mut Ui, e: EventListEvent) {
        let p = &mut self.session.project;
        let l = &mut self.event_list.list;
        let edited = match e {
            EventListEvent::Selected(rows) => {
                l.select(&rows);
                false
            }
            EventListEvent::CellEdited { row, column, text } => {
                // A refused value changes nothing: the cell shows what it held again below.
                l.edit_cell(p, row, column, &text);
                true
            }
            EventListEvent::Context { row, at } => {
                if let Some(r) = row {
                    // The click chose its row unless it was chosen: the menu counts the selection.
                    if !l.selection.contains(&r) {
                        l.select(&[r]);
                    }
                }
                let rows = l.context_menu(row);
                self.event_list.menu_row = row;
                if !rows.is_empty()
                    && let Some(panel) = self
                        .main_view()
                        .and_then(|i| self.views[i].1.event_list.as_ref())
                {
                    panel.show_menu(ui, &rows, at);
                }
                false
            }
            EventListEvent::Menu(id) => {
                let row = self.event_list.menu_row.take();
                self.event_list.list.menu_choice(p, row, id)
            }
            EventListEvent::AddType(i) => {
                l.add_type = i;
                false
            }
            EventListEvent::Add => l.add(p),
            EventListEvent::Delete => l.delete_selected(p),
        };
        if edited {
            self.show_arrangement(ui);
        } else {
            self.show_event_list(ui);
        }
    }
}
