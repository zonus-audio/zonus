//! The MIDI event list panel without its table (C++ `src/app/MidiEventListPanel.cpp`): it follows
//! the selected MIDI clip, holds its rows and what each cell says, and turns a typed cell, an Add,
//! an Insert Before/After and a Delete into one undoable write of the clip. The rows, the cells and
//! the edits themselves are `midi_event_list`'s; this is what the panel adds on top.

use zonus_box::Uuid;
use zonus_model::meter_map::MeterMap;
use zonus_model::project::Project;
use zonus_model::tempo_map::PPQN;

use crate::menu_rows::{MenuRow, item};
use crate::midi_event_list::{
    ALL_TYPE_NAMES, Column, Lists, PositionContext, Row, add_row, build, cell_text, insert_tick,
    is_editable, remove_rows, set_cell,
};
use crate::piano_roll_edit::commit_lists;

const PQ: i64 = PPQN as i64;

/// The add-type combo's first choice: "CC", what somebody opens the list for.
pub const DEFAULT_ADD_TYPE: usize = 1;

/// The columns' widths, as C++ gives them.
pub fn column_width(c: Column) -> f32 {
    match c {
        Column::Position => 90.0,
        Column::Type => 110.0,
        Column::Channel => 44.0,
        _ => 80.0,
    }
}

/// The context menu's ids: Delete, then Insert Before / Insert After (Add below the rows) by type.
pub const MENU_DELETE: u32 = 0xF520_0001;
const MENU_BEFORE: u32 = 0xF520_0100;
const MENU_AFTER: u32 = 0xF520_0200;

#[derive(Clone, Debug, Default)]
pub struct EventListPanel {
    /// The clip shown; nil before one was selected.
    pub clip: Uuid,
    pub lists: Lists,
    pub rows: Vec<Row>,
    /// Rows selected, by index into `rows`, ascending.
    pub selection: Vec<usize>,
    /// Into `ALL_TYPE_NAMES`: what Add makes.
    pub add_type: usize,
    meter: Option<MeterMap>,
    /// `timeline_start_tick - window_offset_tick`: a content tick to a timeline one.
    shift_ticks: i64,
}

impl EventListPanel {
    pub fn new() -> Self {
        Self {
            add_type: DEFAULT_ADD_TYPE,
            ..Self::default()
        }
    }

    /// Follows the selection: the first selected MIDI clip, when it is another. True when it moved.
    /// Nothing selected keeps the clip shown, as C++ does.
    pub fn follow(&mut self, p: &Project, selected: &[Uuid]) -> bool {
        let Some(id) = selected.iter().copied().find(|c| p.midi_clip(*c).is_some()) else {
            return false;
        };
        if id == self.clip {
            return false;
        }
        self.clip = id;
        self.selection.clear();
        self.refresh(p);
        true
    }

    /// Reads the clip and the meter again: after an edit here, an undo, or one made elsewhere.
    pub fn refresh(&mut self, p: &Project) {
        let clip = p.midi_clip(self.clip);
        if clip.is_none() {
            self.clip = Uuid::nil();
        }
        self.lists = clip.as_ref().map(Lists::from_clip).unwrap_or_default();
        self.shift_ticks = clip
            .as_ref()
            .map_or(0, |c| c.timeline_start_tick - c.window_offset_tick);
        self.meter = Some(p.meter_map());
        self.rows = build(&self.lists);
        let n = self.rows.len();
        self.selection.retain(|&i| i < n);
    }

    pub fn has_clip(&self) -> bool {
        !self.clip.is_nil()
    }

    /// The line over the table.
    pub fn header(&self) -> String {
        if !self.has_clip() {
            return "No MIDI clip selected".into();
        }
        format!(
            "{} notes, {} events",
            self.lists.notes.len(),
            self.lists.events.len()
        )
    }

    fn context(&self) -> PositionContext<'_> {
        PositionContext {
            meter: self.meter.as_ref(),
            shift_ticks: self.shift_ticks,
        }
    }

    /// Every row's cells, in `Column::ALL` order: what the table shows.
    pub fn cells(&self) -> Vec<[String; 6]> {
        let ctx = self.context();
        self.rows
            .iter()
            .map(|r| Column::ALL.map(|c| cell_text(&self.lists, r, c, &ctx)))
            .collect()
    }

    /// Whether the cell opens for typing; a refused one is drawn muted.
    pub fn editable(&self, row: usize, column: usize) -> bool {
        match (self.rows.get(row), Column::ALL.get(column)) {
            (Some(r), Some(&c)) => is_editable(&self.lists, r, c),
            _ => false,
        }
    }

    /// Text typed into a cell, written as one undo step. False when it was not a value for that
    /// column (nothing written, the cell shows what it held).
    pub fn edit_cell(&mut self, p: &mut Project, row: usize, column: usize, text: &str) -> bool {
        let (Some(r), Some(&c)) = (self.rows.get(row).copied(), Column::ALL.get(column)) else {
            return false;
        };
        let mut edited = self.lists.clone();
        if !set_cell(&mut edited, &r, c, text, &self.context()) {
            return false;
        }
        self.commit(p, &edited, None)
    }

    /// Add: a row of the combo's type a beat after the last, selected.
    pub fn add(&mut self, p: &mut Project) -> bool {
        let wanted = ALL_TYPE_NAMES[self.add_type.min(ALL_TYPE_NAMES.len() - 1)];
        let tick = self.rows.last().map_or(0, |r| r.tick + PQ);
        self.add_at(p, wanted, tick)
    }

    /// A row of `wanted` half way to the neighbour before or after `row`, selected.
    pub fn insert_beside(
        &mut self,
        p: &mut Project,
        row: usize,
        before: bool,
        wanted: &str,
    ) -> bool {
        if !self.has_clip() || row >= self.rows.len() {
            return false;
        }
        let tick = insert_tick(&self.rows, row, before);
        self.add_at(p, wanted, tick)
    }

    fn add_at(&mut self, p: &mut Project, wanted: &str, tick: i64) -> bool {
        if !self.has_clip() {
            return false;
        }
        let mut edited = self.lists.clone();
        let Some(at) = add_row(&mut edited, wanted, tick, 1, 100, PQ / 4) else {
            return false;
        };
        self.commit(p, &edited, Some(at))
    }

    /// The selected rows removed together, one undo step.
    pub fn delete_selected(&mut self, p: &mut Project) -> bool {
        if self.selection.is_empty() || !self.has_clip() {
            return false;
        }
        let mut edited = self.lists.clone();
        remove_rows(&mut edited, self.selection.clone());
        self.selection.clear();
        self.commit(p, &edited, None)
    }

    fn commit(&mut self, p: &mut Project, edited: &Lists, select: Option<usize>) -> bool {
        if !commit_lists(p, self.clip, edited) {
            return false;
        }
        self.refresh(p);
        if let Some(at) = select {
            self.selection = vec![at.min(self.rows.len().saturating_sub(1))];
        }
        true
    }

    /// The table's selection changed.
    pub fn select(&mut self, rows: &[usize]) {
        let n = self.rows.len();
        self.selection = rows.iter().copied().filter(|&i| i < n).collect();
        self.selection.sort_unstable();
        self.selection.dedup();
    }

    /// The right click's menu: on a row, Insert Before / Insert After / Delete (the selection's
    /// count named); below the rows, Add. Empty with no clip.
    pub fn context_menu(&self, row: Option<usize>) -> Vec<MenuRow> {
        if !self.has_clip() {
            return Vec::new();
        }
        let types = |base: u32| -> Vec<MenuRow> {
            ALL_TYPE_NAMES
                .iter()
                .enumerate()
                .map(|(i, t)| item(base + i as u32, t))
                .collect()
        };
        match row.filter(|&r| r < self.rows.len()) {
            Some(_) => {
                let n = self.selection.len();
                let delete = if n > 1 {
                    format!("Delete {n} Events")
                } else {
                    "Delete Event".into()
                };
                vec![
                    MenuRow::Submenu {
                        title: "Insert Before".into(),
                        rows: types(MENU_BEFORE),
                    },
                    MenuRow::Submenu {
                        title: "Insert After".into(),
                        rows: types(MENU_AFTER),
                    },
                    MenuRow::Separator,
                    item(MENU_DELETE, &delete),
                ]
            }
            None => vec![MenuRow::Submenu {
                title: "Add".into(),
                rows: types(MENU_AFTER),
            }],
        }
    }

    /// The menu's choice for the row it was opened on. Below the rows, a type is the combo's
    /// choice and an Add, as C++ does.
    pub fn menu_choice(&mut self, p: &mut Project, row: Option<usize>, id: u32) -> bool {
        let row = row.filter(|&r| r < self.rows.len());
        let n = ALL_TYPE_NAMES.len() as u32;
        if id == MENU_DELETE {
            return self.delete_selected(p);
        }
        let (before, i) = if (MENU_BEFORE..MENU_BEFORE + n).contains(&id) {
            (true, id - MENU_BEFORE)
        } else if (MENU_AFTER..MENU_AFTER + n).contains(&id) {
            (false, id - MENU_AFTER)
        } else {
            return false;
        };
        let wanted = ALL_TYPE_NAMES[i as usize];
        match row {
            Some(r) => self.insert_beside(p, r, before, wanted),
            None if !before => {
                self.add_type = i as usize;
                self.add(p)
            }
            None => false,
        }
    }
}
