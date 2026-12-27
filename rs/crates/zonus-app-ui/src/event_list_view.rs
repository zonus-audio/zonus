//! The MIDI event list panel (C++ `MidiEventListPanel`): a row of the clip's count, the type to
//! add, Add and Delete, over the toolkit's table of the clip's notes and events, its cells typed
//! into in place. It shows what the app gives it (`zonus_app_core::event_list_panel`) and reports
//! the selection, a typed cell, a right click, the menu's choice, the add type and the two
//! buttons; what they do is the app's.
//!
//! Delete and Backspace on the table delete the selected rows:
//! they are the keymap's `eventList` context, which the app resolves while the table has the focus
//! (`focused`), so a field open over a cell takes them first.

use std::cell::RefCell;
use std::rc::Rc;

use zonus_app_core::event_list_panel::column_width;
use zonus_app_core::menu_rows::MenuRow;
use zonus_app_core::midi_event_list::{ALL_TYPE_NAMES, Column as EventColumn};
use zonus_ui::taffy::prelude::*;
use zonus_ui::{
    Action, Button, ButtonAction, Column, Combo, ComboAction, EventCtx, Label, MenuAction,
    PaintCtx, Point, Table, TableAction, Ui, Widget, WidgetId, tokens,
};

use crate::arrangement::grow;

/// What the panel reports.
#[derive(Clone, Debug, PartialEq)]
pub enum EventListEvent {
    /// The rows selected, by index.
    Selected(Vec<usize>),
    /// Text typed into a cell and committed.
    CellEdited {
        row: usize,
        column: usize,
        text: String,
    },
    /// A right click on a row, or below the rows (`None`); `at` in the table's pixels.
    Context {
        row: Option<usize>,
        at: Point,
    },
    /// The context menu's choice.
    Menu(u32),
    /// The add-type combo's choice, into `ALL_TYPE_NAMES`.
    AddType(usize),
    Add,
    /// The Delete button, or the `eventList.deleteEvents` keys.
    Delete,
}

/// The panel's own box: it paints the panel and takes the context menu's choice off the table.
struct EventListBox;

/// What the box submits: the menu's choice.
#[derive(Clone, Copy, Debug, PartialEq)]
enum BoxAction {
    Menu(u32),
}

impl Widget for EventListBox {
    fn layout_with_taffy(&self) -> bool {
        true
    }

    fn paint(&mut self, ctx: &mut PaintCtx) {
        let colour = ctx.colour(tokens::PANEL, ctx.state());
        ctx.fill(ctx.bounds(), colour);
    }

    fn on_child_action(&mut self, ctx: &mut EventCtx, action: &Action) -> bool {
        let Some(&MenuAction::Chosen(id)) = action.get::<MenuAction>() else {
            return false;
        };
        ctx.submit(BoxAction::Menu(id));
        true
    }
}

/// What the table shows: the cells, and which of them open for typing.
#[derive(Default)]
struct Shown {
    cells: Vec<[String; 6]>,
    editable: Vec<[bool; 6]>,
}

pub struct EventListPanel {
    root: WidgetId,
    pub table: WidgetId,
    header: WidgetId,
    add_type: WidgetId,
    pub add: WidgetId,
    pub delete: WidgetId,
    shown: Rc<RefCell<Shown>>,
}

impl EventListPanel {
    /// The panel inside `parent`.
    pub fn build(ui: &mut Ui, parent: WidgetId) -> Option<Self> {
        let root = ui.add_child_styled(
            parent,
            EventListBox,
            Style {
                display: Display::Flex,
                flex_direction: FlexDirection::Column,
                min_size: Size {
                    width: length(0.0),
                    height: length(0.0),
                },
                ..grow()
            },
        )?;
        let bar = ui.add_child_styled(
            root,
            // Clipped: in a narrow dock the count wraps, and only its first line shows.
            zonus_ui::Container::new().clipped(),
            Style {
                display: Display::Flex,
                flex_direction: FlexDirection::Row,
                align_items: AlignItems::CENTER,
                gap: Size {
                    width: length(4.0),
                    height: length(0.0),
                },
                padding: Rect {
                    left: length(6.0),
                    right: length(6.0),
                    top: length(2.0),
                    bottom: length(2.0),
                },
                size: Size {
                    width: auto(),
                    height: length(24.0),
                },
                flex_shrink: 0.0,
                ..Style::DEFAULT
            },
        )?;
        let header = ui.add_child_styled(
            bar,
            Label::new("No MIDI clip selected"),
            Style {
                flex_grow: 1.0,
                align_self: Some(AlignSelf::FLEX_START),
                margin: Rect {
                    left: zero(),
                    right: zero(),
                    top: length(2.0),
                    bottom: zero(),
                },
                min_size: Size {
                    width: length(0.0),
                    height: auto(),
                },
                ..Style::DEFAULT
            },
        )?;
        let fixed = |w: f32| Style {
            size: Size {
                width: length(w),
                height: length(20.0),
            },
            flex_shrink: 0.0,
            ..Style::DEFAULT
        };
        let add_type = ui.add_child_styled(
            bar,
            Combo::new(
                &ALL_TYPE_NAMES,
                zonus_app_core::event_list_panel::DEFAULT_ADD_TYPE,
            ),
            fixed(130.0),
        )?;
        let add = ui.add_child_styled(bar, Button::new("Add").compact(), fixed(52.0))?;
        let delete = ui.add_child_styled(bar, Button::new("Delete").compact(), fixed(66.0))?;

        let shown: Rc<RefCell<Shown>> = Rc::default();
        let (cells, allows) = (Rc::clone(&shown), Rc::clone(&shown));
        let columns = EventColumn::ALL
            .iter()
            .map(|&c| Column::new(c.name(), column_width(c)))
            .collect();
        let table = Table::new(columns, 0, move |r, c| {
            cells
                .borrow()
                .cells
                .get(r)
                .map(|row| row[c].clone())
                .unwrap_or_default()
        })
        .editable(move |r, c| {
            allows
                .borrow()
                .editable
                .get(r)
                .is_some_and(|row| row.get(c).copied().unwrap_or(false))
        })
        .multi();
        let table = ui.add_child_styled(
            root,
            table,
            Style {
                min_size: Size {
                    width: length(0.0),
                    height: length(0.0),
                },
                ..grow()
            },
        )?;
        Some(Self {
            root,
            table,
            header,
            add_type,
            add,
            delete,
            shown,
        })
    }

    /// The clip as it is now: the line over the table, its rows (each cell's text and whether it
    /// opens for typing), the rows selected and the add type. Add and Delete stay enabled, as in
    /// C++: with no clip or no selection they do nothing.
    pub fn show(
        &self,
        ui: &mut Ui,
        header: &str,
        cells: Vec<[String; 6]>,
        editable: Vec<[bool; 6]>,
        selected: &[usize],
        add_type: usize,
    ) {
        ui.with_widget::<Label, _>(self.header, |l, ctx| {
            if l.text() != header {
                l.set_text(ctx, header);
            }
        });
        let changed = {
            let s = self.shown.borrow();
            s.cells != cells || s.editable != editable
        };
        if changed {
            let n = cells.len();
            let same_count = self.shown.borrow().cells.len() == n;
            *self.shown.borrow_mut() = Shown { cells, editable };
            // A refused edit shows its old text again; a new count lays the rows out anew.
            ui.with_widget::<Table, _>(self.table, |t, ctx| {
                if same_count {
                    t.refresh(ctx);
                } else {
                    t.set_count(ctx, n);
                }
            });
        }
        ui.with_widget::<Table, _>(self.table, |t, ctx| {
            if t.selected() != selected {
                t.set_selected(ctx, selected);
            }
        });
        ui.with_widget::<Combo, _>(self.add_type, |c, ctx| {
            if c.selected() != add_type {
                c.set_selected(ctx, add_type);
            }
        });
    }

    /// Opens the context menu `rows` at the table's point `at`; the choice comes back as
    /// `EventListEvent::Menu`.
    pub fn show_menu(&self, ui: &mut Ui, rows: &[MenuRow], at: Point) {
        let Some(table) = ui.rect(self.table) else {
            return;
        };
        let Some(root) = ui.rect(self.root) else {
            return;
        };
        let at = Point::new(at.x + table.x - root.x, at.y + table.y - root.y);
        ui.with_widget::<EventListBox, _>(self.root, |_, ctx| {
            crate::context_menu::show(ctx, rows, at, &Default::default());
        });
    }

    /// The table has the keyboard's focus.
    pub fn focused(&self, ui: &Ui) -> bool {
        ui.window_of(self.table)
            .and_then(|w| ui.focused(w))
            .is_some_and(|f| f == self.table)
    }

    /// The panel's event, if `action` is one.
    pub fn on_action(&self, action: &Action) -> Option<EventListEvent> {
        if action.source == self.root {
            let BoxAction::Menu(id) = action.get::<BoxAction>()?;
            return Some(EventListEvent::Menu(*id));
        }
        if action.source == self.table {
            return match action.get::<TableAction>()? {
                TableAction::Selected(s) => Some(EventListEvent::Selected(s.clone())),
                TableAction::CellEdited { row, column, text } => Some(EventListEvent::CellEdited {
                    row: *row,
                    column: *column,
                    text: text.clone(),
                }),
                TableAction::Context { row, at } => {
                    Some(EventListEvent::Context { row: *row, at: *at })
                }
                _ => None,
            };
        }
        if action.source == self.add_type {
            let ComboAction::Selected(i) = action.get::<ComboAction>()?;
            return Some(EventListEvent::AddType(*i));
        }
        action.get::<ButtonAction>()?;
        if action.source == self.add {
            Some(EventListEvent::Add)
        } else if action.source == self.delete {
            Some(EventListEvent::Delete)
        } else {
            None
        }
    }
}
