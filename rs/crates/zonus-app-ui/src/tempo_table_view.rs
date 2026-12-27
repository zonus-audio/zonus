//! The Tempo Map panel (the C++ `TempoMapTable`): the toolkit's table of the tempo points over the
//! verbs -- Delete Selected, Average BPM, Merge to One, Snap to Grid -- and "+ Add tempo change".
//! It shows what the app gives it (`tempo_table::rows`) and reports the selection, an activated
//! row, a clicked cell and a verb; what they do is the app's.

use std::cell::RefCell;
use std::rc::Rc;

use zonus_app_core::tempo_table::{COLUMNS, TableVerb, VERBS};
use zonus_ui::taffy::prelude::*;
use zonus_ui::{Action, Button, ButtonAction, Column, Container, Table, TableAction, Ui, WidgetId};

use crate::arrangement::grow;

/// What the panel reports.
#[derive(Clone, Debug, PartialEq)]
pub enum TempoTableEvent {
    /// The rows selected, by index: the tempo points.
    Selected(Vec<usize>),
    /// A row's double click or Return: its point's editor.
    Activated(usize),
    /// A single click on a cell: its row, its column (the Type toggle, the ×).
    CellClicked {
        row: usize,
        column: usize,
    },
    Verb(TableVerb),
}

pub struct TempoTablePanel {
    pub table: WidgetId,
    buttons: Vec<(WidgetId, TableVerb)>,
    rows: Rc<RefCell<Vec<[String; 5]>>>,
}

impl TempoTablePanel {
    /// The panel inside `parent`, which becomes a flex column.
    pub fn build(ui: &mut Ui, parent: WidgetId) -> Option<Self> {
        ui.set_style(
            parent,
            Style {
                display: Display::Flex,
                flex_direction: FlexDirection::Column,
                ..Style::DEFAULT
            },
        );
        let rows: Rc<RefCell<Vec<[String; 5]>>> = Rc::default();
        let cells = Rc::clone(&rows);
        let columns = COLUMNS.iter().map(|(t, w)| Column::new(*t, *w)).collect();
        let table = Table::new(columns, 0, move |r, c| {
            cells
                .borrow()
                .get(r)
                .map(|row| row[c].clone())
                .unwrap_or_default()
        })
        .multi();
        let table = ui.add_child_styled(
            parent,
            table,
            Style {
                min_size: Size {
                    width: length(0.0),
                    height: length(0.0),
                },
                ..grow()
            },
        )?;
        let bar = |ui: &mut Ui| {
            ui.add_child_styled(
                parent,
                Container::new(),
                Style {
                    display: Display::Flex,
                    flex_direction: FlexDirection::Row,
                    gap: Size {
                        width: length(4.0),
                        height: length(0.0),
                    },
                    padding: Rect {
                        left: length(4.0),
                        right: length(4.0),
                        top: length(4.0),
                        bottom: length(4.0),
                    },
                    ..Style::DEFAULT
                },
            )
        };
        let (actions, add) = (bar(ui)?, bar(ui)?);
        let mut buttons = Vec::new();
        for (verb, label) in VERBS {
            let row = if verb == TableVerb::Add { add } else { actions };
            let b = ui.add_child_styled(row, Button::new(label).compact(), grow())?;
            buttons.push((b, verb));
        }
        Some(Self {
            table,
            buttons,
            rows,
        })
    }

    /// The rows as they are now, the points selected (the tempo lane's too), and which verbs can
    /// act.
    pub fn show(
        &self,
        ui: &mut Ui,
        rows: Vec<[String; 5]>,
        selected: &[usize],
        enabled: impl Fn(TableVerb) -> bool,
    ) {
        // A scroll shows the arrangement again with nothing here changed: the rows stay as they are.
        if *self.rows.borrow() != rows {
            let n = rows.len();
            *self.rows.borrow_mut() = rows;
            ui.with_widget::<Table, _>(self.table, |t, ctx| t.set_count(ctx, n));
        }
        // Reports nothing: a selection made in the lane does not come back as the table's.
        ui.with_widget::<Table, _>(self.table, |t, ctx| {
            if t.selected() != selected {
                t.set_selected(ctx, selected);
            }
        });
        for &(b, verb) in &self.buttons {
            let on = enabled(verb);
            ui.with_widget::<Button, _>(b, |w, ctx| w.set_enabled(ctx, on));
        }
    }

    /// The panel's event, if `action` is one.
    pub fn on_action(&self, action: &Action) -> Option<TempoTableEvent> {
        if action.source == self.table {
            return match action.get::<TableAction>()? {
                TableAction::Selected(s) => Some(TempoTableEvent::Selected(s.clone())),
                TableAction::Activated(i) => Some(TempoTableEvent::Activated(*i)),
                &TableAction::CellClicked { row, column } => {
                    Some(TempoTableEvent::CellClicked { row, column })
                }
                _ => None,
            };
        }
        action.get::<ButtonAction>()?;
        self.buttons
            .iter()
            .find(|(b, _)| *b == action.source)
            .map(|&(_, verb)| TempoTableEvent::Verb(verb))
    }
}
