//! What the routing matrix draws (C++ `SendMatrixViewPaint.cpp`): the columns' names, a row's
//! header, and per cell the parent feed, a blocked or empty cell, one send as heard now, or several.

use zonus_app_core::send_matrix_edit::{Live, MatrixEdit};
use zonus_app_core::send_matrix_scene::{Cell, ParentCell, RowHead, scene};
use zonus_box::Uuid;
use zonus_model::project::{Project, SendChannels};

fn kinds(cells: &[(zonus_app_core::geometry::Rect, Cell)]) -> String {
    cells
        .iter()
        .map(|(_, c)| match c {
            Cell::Parent(ParentCell::Here(l)) => format!("P[{l}]"),
            Cell::Parent(ParentCell::Off) => "P-off".into(),
            Cell::Parent(ParentCell::Take) => "P+".into(),
            Cell::Blocked => "#".into(),
            Cell::Empty => ".".into(),
            Cell::One(s) => format!("1[{} {}]", s.badge, s.db),
            Cell::Several { title, .. } => title.clone(),
        })
        .collect::<Vec<_>>()
        .join(" ")
}

#[test]
fn each_cell_says_what_it_holds_and_a_held_level_shows_before_it_is_written() {
    let mut p = Project::new();
    p.ensure_master_track();
    let six = p.add_track("Six", Uuid::nil());
    let bus = p.add_track("Bus", Uuid::nil());
    p.set_track_channels(six, 6);
    let ch = |a, b| SendChannels {
        src_first: a,
        src_count: b,
        dst_first: 0,
    };
    p.add_send(six, bus, 0.5, false, 0.0, ch(2, 2));
    p.set_master_send(bus, false);
    let mut m = MatrixEdit::default();
    m.refresh(&p, &[("Phones".into(), 2)]);
    let s = scene(&m, &p);
    let heads: Vec<&str> = s.columns.iter().map(|c| c.text.as_str()).collect();
    assert_eq!(heads, ["Six  6 ch", "Bus", "Phones"]);
    assert_eq!(s.hardware_x, Some(s.columns[2].x));
    assert!(matches!(
        &s.rows[0].1,
        RowHead::Track { channels, fold: Some(false), .. } if channels == "6 ch"
    ));
    let got = kinds(&s.cells);
    println!("{got}");
    assert_eq!(
        got, "P[1/2\u{2192}1/2] # 1[3/4\u{2192}1/2 -6.0] . P-off . # .",
        "Six feeds the master what it can carry; Bus's feed is off"
    );

    // The level the wheel holds is what the cell shows.
    let rect = zonus_app_core::send_matrix::cell_buttons(m.grid().cell_bounds(0, 2)).level;
    m.wheel(&p, rect.x + 2, rect.y + 2, 1.0);
    let Live::Gain(_, g) = m.live().expect("the wheel") else {
        panic!()
    };
    let Cell::One(one) = &scene(&m, &p).cells[2].1 else {
        panic!()
    };
    assert_eq!(one.db, zonus_app_core::strip_math::gain_db_label(g));
    assert!(one.routed, "3/4 is not all of it");
}

#[test]
fn a_row_with_channels_that_never_arrive_carries_the_markers_count() {
    let mut p = Project::new();
    p.ensure_master_track();
    let six = p.add_track("Six", Uuid::nil());
    p.set_track_channels(six, 6);
    let mut m = MatrixEdit::default();
    m.refresh(&p, &[]);
    m.set_lost(vec![(six, 4)]);
    let s = scene(&m, &p);
    assert!(matches!(
        &s.rows[0].1,
        RowHead::Track { lost: Some(l), .. } if l == "4 ch"
    ));
    m.set_lost(Vec::new());
    assert!(matches!(
        &scene(&m, &p).rows[0].1,
        RowHead::Track { lost: None, .. }
    ));
}
