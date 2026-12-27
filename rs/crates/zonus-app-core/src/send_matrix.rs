//! The routing matrix's grid as numbers (the C++ `SendMatrixView`'s `rebuild`, `rowAt`,
//! `columnAt`, `cellBounds` and `matrixgeom`): source rows by destination columns -- the parent
//! feed, every track but the master, then after a gap the hardware output busses -- and the parts
//! of a cell holding one send. What a cell holds is `routing_matrix`.

use zonus_box::Uuid;

use crate::geometry::Rect;

/// Source rows: a track's name and width, or a channel group.
pub const ROW_HEADER_W: i32 = 156;
/// The parent feed's column, before the track columns.
pub const PARENT_COL_W: i32 = 72;
/// Destination names on top, drawn vertically.
pub const COL_HEADER_H: i32 = 96;
pub const CELL_W: i32 = 72;
/// C++ 58; 72 here, for a level knob and a pan knob with their read-outs (the person's choice of
/// 2026-10-23 over C++'s level area and pan bar).
pub const CELL_H: i32 = 72;
/// A send's channels ("3/4→1/2") across the top of its cell.
pub const BADGE_H: i32 = 13;
/// The four mini-buttons at the bottom of a send cell.
pub const BUTTON_ROW_H: i32 = 17;
/// Between the track columns and the hardware ones.
pub const HARDWARE_GAP: i32 = 10;
/// The knobs' row.
const KNOB_ROW_H: i32 = 28;
/// A knob's side.
const KNOB: i32 = 24;

/// What a column is a destination of.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ColumnKind {
    Parent,
    Track(Uuid),
    Hardware,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Column {
    pub kind: ColumnKind,
    /// A hardware column's bus.
    pub bus: String,
    pub name: String,
    /// Its channels.
    pub width: i32,
    pub x: i32,
    pub w: i32,
}

/// The grid: its columns and how many rows it has.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Grid {
    pub columns: Vec<Column>,
    pub rows: usize,
}

impl Grid {
    /// The columns for `tracks` (id, name, width; the master left out) and the hardware `busses`
    /// (name, width), over `rows` rows.
    pub fn new(tracks: &[(Uuid, String, i32)], busses: &[(String, i32)], rows: usize) -> Self {
        let mut x = ROW_HEADER_W;
        let mut columns = vec![Column {
            kind: ColumnKind::Parent,
            bus: String::new(),
            name: "parent".into(),
            width: 2,
            x,
            w: PARENT_COL_W,
        }];
        x += PARENT_COL_W;
        for (id, name, width) in tracks {
            columns.push(Column {
                kind: ColumnKind::Track(*id),
                bus: String::new(),
                name: name.clone(),
                width: *width,
                x,
                w: CELL_W,
            });
            x += CELL_W;
        }
        if !busses.is_empty() {
            x += HARDWARE_GAP;
        }
        for (bus, width) in busses {
            columns.push(Column {
                kind: ColumnKind::Hardware,
                bus: bus.clone(),
                name: bus.clone(),
                width: *width,
                x,
                w: CELL_W,
            });
            x += CELL_W;
        }
        Self { columns, rows }
    }

    /// Its width and height.
    pub fn size(&self) -> (i32, i32) {
        let w = self.columns.last().map_or(ROW_HEADER_W, |c| c.x + c.w);
        (w.max(1), COL_HEADER_H + self.rows as i32 * CELL_H)
    }

    pub fn row_at(&self, y: i32) -> Option<usize> {
        if y < COL_HEADER_H {
            return None;
        }
        let r = ((y - COL_HEADER_H) / CELL_H) as usize;
        (r < self.rows).then_some(r)
    }

    pub fn column_at(&self, x: i32) -> Option<usize> {
        self.columns.iter().position(|c| x >= c.x && x < c.x + c.w)
    }

    pub fn cell_bounds(&self, row: usize, col: usize) -> Rect {
        let c = &self.columns[col];
        Rect::new(c.x, COL_HEADER_H + row as i32 * CELL_H, c.w, CELL_H).reduced(1, 1)
    }

    pub fn row_header_bounds(&self, row: usize) -> Rect {
        Rect::new(0, COL_HEADER_H + row as i32 * CELL_H, ROW_HEADER_W, CELL_H)
    }
}

/// A send cell's parts: its channels across the top, a level knob and a pan knob side by side with
/// their read-outs under them, and tap, mute, phase and remove along the bottom.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct CellButtons {
    pub badge: Rect,
    /// The level knob.
    pub level: Rect,
    /// The pan knob.
    pub pan: Rect,
    /// The level's dB under its knob.
    pub level_label: Rect,
    /// The pan's read-out under its knob.
    pub pan_label: Rect,
    pub tap: Rect,
    pub mute: Rect,
    pub phase: Rect,
    pub remove: Rect,
}

pub fn cell_buttons(cell: Rect) -> CellButtons {
    let mut c = cell;
    let badge = c.cut_top(BADGE_H);
    let mut knobs = c.cut_top(KNOB_ROW_H);
    let mut labels = c.cut_top((c.h - BUTTON_ROW_H).max(0));
    let half = knobs.w / 2;
    let square = |r: Rect| {
        let side = KNOB.min(r.w).min(r.h);
        Rect::new(r.x + (r.w - side) / 2, r.y + (r.h - side) / 2, side, side)
    };
    let level = square(knobs.cut_left(half));
    let pan = square(knobs);
    let level_label = labels.cut_left(half);
    let bw = c.w / 4;
    let tap = c.cut_left(bw);
    let mute = c.cut_left(bw);
    let phase = c.cut_left(bw);
    CellButtons {
        badge,
        level,
        pan,
        level_label,
        pan_label: labels,
        tap,
        mute,
        phase,
        remove: c,
    }
}
