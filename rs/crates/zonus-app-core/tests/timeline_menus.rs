//! The tempo and marker lanes' menus (C++ `TempoLane::showContextMenu`, `MarkerLane`'s menus): what
//! each offers on the selection, and what each choice does.

use zonus_app_core::arrangement::Arrangement;
use zonus_app_core::menu_rows::MenuRow;
use zonus_app_core::timeline_menus::{self as tm, MarkerOutcome};
use zonus_app_core::view_state::ViewState;
use zonus_model::project::Project;

const SR: i64 = 48000;

fn fx() -> (Project, ViewState, Arrangement) {
    let mut p = Project::new();
    p.set_sample_rate(SR as f64);
    p.set_tempo(120.0);
    p.graph_mut().clear_history();
    let mut v = ViewState::default();
    v.set_meter_map(p.meter_map());
    let mut a = Arrangement::default();
    a.refresh(&p, &v);
    a.set_size(&v, 800.0, 400.0);
    (p, v, a)
}

fn enabled(rows: &[MenuRow], id: u32) -> bool {
    rows.iter()
        .any(|r| matches!(r, MenuRow::Item { id: i, enabled: true, .. } if *i == id))
}

#[test]
fn the_tempo_menu_never_deletes_the_anchor_and_acts_on_the_selection() {
    let (mut p, mut v, _) = fx();
    p.add_tempo_point(4.0, 140.0, false);
    p.add_tempo_point(8.0, 100.0, false);
    v.select_tempo_point(0);
    let rows = tm::tempo_menu(&v);
    assert!(
        !enabled(&rows, tm::TEMPO_DELETE),
        "the anchor alone cannot go"
    );
    assert!(
        !enabled(&rows, tm::TEMPO_AVERAGE),
        "one point has no average"
    );

    v.select_tempo_points(vec![1, 2]);
    assert!(enabled(&tm::tempo_menu(&v), tm::TEMPO_AVERAGE));
    assert!(tm::perform_tempo(&mut p, &mut v, tm::TEMPO_AVERAGE, 0));
    let bpms: Vec<f64> = p.tempo_map().points().iter().map(|q| q.bpm).collect();
    assert_eq!(bpms, [120.0, 120.0, 120.0], "140 and 100 average to 120");
    tm::perform_tempo(&mut p, &mut v, tm::TEMPO_DELETE, 0);
    assert_eq!(p.tempo_map().points().len(), 1);
    assert!(v.selected_tempo_points().is_empty());
}

#[test]
fn select_either_side_of_the_playhead_compares_grid_beats() {
    let (mut p, mut v, _) = fx();
    p.add_tempo_point(4.0, 120.0, false);
    p.add_tempo_point(8.0, 120.0, false);
    // The playhead at 3 s is beat 6 at 120 BPM.
    tm::perform_tempo(&mut p, &mut v, tm::TEMPO_SELECT_RIGHT, 3 * SR);
    assert_eq!(v.selected_tempo_points(), [2]);
    tm::perform_tempo(&mut p, &mut v, tm::TEMPO_SELECT_LEFT, 3 * SR);
    assert_eq!(v.selected_tempo_points(), [0, 1]);
    tm::perform_tempo(&mut p, &mut v, tm::TEMPO_INVERT, 0);
    assert_eq!(v.selected_tempo_points(), [2]);
    // A bar alignment moves the points' grid beats and the playhead's alike: the same sides.
    p.set_grid_beat_offset(2.0);
    tm::perform_tempo(&mut p, &mut v, tm::TEMPO_SELECT_RIGHT, 3 * SR);
    assert_eq!(v.selected_tempo_points(), [2]);
    // At 2 s point 1 is exactly on the playhead, and "right of it" includes it.
    tm::perform_tempo(&mut p, &mut v, tm::TEMPO_SELECT_RIGHT, 2 * SR);
    assert_eq!(v.selected_tempo_points(), [1, 2]);
}

#[test]
fn a_markers_menu_renames_colours_loops_and_deletes_and_the_lanes_adds() {
    let (mut p, mut v, a) = fx();
    let flag = p.add_marker(SR, "A", 0, 0);
    let region = p.add_marker(4 * SR, "B", 0, 2 * SR);
    let has = |rows: &[MenuRow], id| enabled(rows, id);
    assert!(
        !has(&tm::marker_menu(&p, Some(flag)), tm::MARKER_LOOP),
        "a flag has no loop"
    );
    let rows = tm::marker_menu(&p, Some(region));
    assert!(has(&rows, tm::MARKER_LOOP) && has(&rows, tm::MARKER_RENAME));
    let outcome =
        |p: &mut Project, v: &mut ViewState, i, id| tm::perform_marker(&a, p, v, i, 0.0, id);
    assert_eq!(
        outcome(&mut p, &mut v, Some(region), tm::MARKER_LOOP),
        MarkerOutcome::Loop(4 * SR, 6 * SR)
    );
    assert_eq!(
        outcome(&mut p, &mut v, Some(flag), tm::MARKER_RENAME),
        MarkerOutcome::Rename(flag)
    );
    outcome(&mut p, &mut v, Some(flag), tm::MARKER_COLOUR + 1);
    assert_eq!(p.markers().markers()[0].colour, 0xff43_c59e, "green");
    outcome(&mut p, &mut v, Some(flag), tm::MARKER_DELETE);
    assert_eq!(p.markers().markers().len(), 1);
    // The lane's: a marker where it was opened, on the grid -- 100 px is beat 3.6, snapped to 4.
    assert_eq!(tm::marker_menu(&p, None).len(), 1);
    let r = tm::perform_marker(&a, &mut p, &mut v, None, 100.0, tm::MARKER_ADD);
    assert_eq!(r, MarkerOutcome::Edited);
    assert_eq!(p.markers().markers()[0].start, 2 * SR);
}
