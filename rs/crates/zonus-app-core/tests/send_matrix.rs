//! The routing matrix's grid as numbers (C++ `SendMatrixView`'s `rebuild`, `rowAt`, `columnAt`,
//! `cellBounds` and `matrixgeom::cellButtons`): the parent column, a column per track, the
//! hardware busses after a gap, a row per source, and a send cell's parts.

use zonus_app_core::geometry::Rect;
use zonus_app_core::send_matrix::{self as sm, ColumnKind};
use zonus_box::Uuid;

#[test]
fn the_columns_are_the_parent_then_the_tracks_then_after_a_gap_the_busses() {
    let (a, b) = (Uuid::new_v4(), Uuid::new_v4());
    let tracks = [(a, "Kick".to_string(), 2), (b, "Kit".to_string(), 6)];
    let busses = [("Phones".to_string(), 2)];
    let g = sm::Grid::new(&tracks, &busses, 3);
    let cols: Vec<(ColumnKind, i32, i32)> = g.columns.iter().map(|c| (c.kind, c.x, c.w)).collect();
    println!("{cols:?} size {:?}", g.size());
    assert_eq!(
        cols,
        [
            (ColumnKind::Parent, 156, 72),
            (ColumnKind::Track(a), 228, 72),
            (ColumnKind::Track(b), 300, 72),
            (ColumnKind::Hardware, 382, 72)
        ]
    );
    assert_eq!(g.columns[2].width, 6);
    assert_eq!(g.size(), (454, 96 + 3 * 72));
    let none = sm::Grid::new(&tracks, &[], 3);
    assert_eq!(none.size().0, 372, "no busses, no gap");
}

#[test]
fn a_point_finds_its_row_and_column_and_a_cell_is_inset_a_pixel() {
    let a = Uuid::new_v4();
    let g = sm::Grid::new(&[(a, "Kick".into(), 2)], &[], 2);
    assert_eq!(g.row_at(95), None, "the column headers");
    assert_eq!(g.row_at(96), Some(0));
    assert_eq!(g.row_at(96 + 72), Some(1));
    assert_eq!(g.row_at(96 + 2 * 72), None, "past the last row");
    assert_eq!(g.column_at(100), None, "the row headers");
    assert_eq!(g.column_at(156), Some(0));
    assert_eq!(g.column_at(228 + 71), Some(1));
    assert_eq!(g.cell_bounds(1, 1), Rect::new(229, 96 + 72 + 1, 70, 70));
    assert_eq!(g.row_header_bounds(1), Rect::new(0, 96 + 72, 156, 72));
}

#[test]
fn a_send_cell_has_its_channels_on_top_two_knobs_with_read_outs_and_four_buttons() {
    let b = sm::cell_buttons(Rect::new(229, 169, 70, 70));
    println!("{b:?}");
    assert_eq!(b.badge, Rect::new(229, 169, 70, 13));
    // The knobs' row is 28 high, each knob 24 square in its half.
    assert_eq!(b.level, Rect::new(229 + 5, 169 + 13 + 2, 24, 24));
    assert_eq!(b.pan, Rect::new(229 + 35 + 5, 169 + 13 + 2, 24, 24));
    assert_eq!(b.level_label, Rect::new(229, 210, 35, 12));
    assert_eq!(b.pan_label, Rect::new(264, 210, 35, 12));
    assert_eq!(b.tap, Rect::new(229, 222, 17, 17));
    assert_eq!(b.mute.x, 246);
    assert_eq!(b.phase.x, 263);
    assert_eq!(b.remove, Rect::new(280, 222, 19, 17));
}
