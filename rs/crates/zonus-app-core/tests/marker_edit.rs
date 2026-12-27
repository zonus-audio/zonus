//! Editing the marker lane (C++ `MarkerLane`'s mouse): ⇧ adds and removes, a drag over empty space
//! draws a region, an edge resizes one, a flag moves, a click locates -- at 120 BPM, 56 px a second.

use zonus_app_core::arrangement::Arrangement;
use zonus_app_core::marker_edit::{MarkerGesture, MarkerRelease, MarkerZone};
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

/// A press at x, a drag to `to`, the release.
fn gesture(p: &mut Project, v: &mut ViewState, a: &Arrangement, x: f32, to: f32) -> MarkerRelease {
    let (g, _) = MarkerGesture::press(a, p, v, x, false, false, None, true);
    let mut g = g.expect("a gesture");
    g.drag_to(a, p, v, to, false);
    g.release(a, p, v, false)
}

#[test]
fn shift_adds_a_named_marker_on_the_grid_and_removes_it() {
    let (mut p, mut v, a) = fx();
    let (_, edited) = MarkerGesture::press(&a, &mut p, &mut v, 100.0, false, true, None, false);
    assert!(edited);
    let ms = p.markers().markers().to_vec();
    assert_eq!(
        (ms.len(), ms[0].start, ms[0].length),
        (1, 2 * SR, 0),
        "beat 4, a flag"
    );
    assert!(!ms[0].name.is_empty(), "named as the list suggests");
    assert_eq!(v.selected_markers(), [0]);
    assert_eq!(a.marker_at(&p, &v, 115.0), Some((0, MarkerZone::Flag)));
    MarkerGesture::press(&a, &mut p, &mut v, 115.0, false, true, None, false);
    assert!(p.markers().markers().is_empty());
}

#[test]
fn a_drag_draws_a_region_an_edge_resizes_it_and_a_flag_moves() {
    let (mut p, mut v, a) = fx();
    assert_eq!(
        gesture(&mut p, &mut v, &a, 56.0, 168.0),
        MarkerRelease::Edited
    );
    let r = p.markers().markers()[0].clone();
    assert_eq!((r.start, r.length), (SR, 2 * SR), "1 s to 3 s");
    assert_eq!(a.marker_at(&p, &v, 167.0), Some((0, MarkerZone::RightEdge)));
    assert_eq!(a.marker_at(&p, &v, 100.0), Some((0, MarkerZone::Body)));
    // The right edge to 4 s, the left one staying.
    assert_eq!(
        gesture(&mut p, &mut v, &a, 168.0, 224.0),
        MarkerRelease::Edited
    );
    let r = p.markers().markers()[0].clone();
    assert_eq!((r.start, r.length), (SR, 3 * SR));
    p.undo();
    assert_eq!(p.markers().markers()[0].length, 2 * SR, "one undo step");
    // The body moves the region, keeping its length and the grip: taken 44 px in and dragged 56,
    // it moves a second (C++ put its start under the pointer, a jump of the grip).
    assert_eq!(
        gesture(&mut p, &mut v, &a, 100.0, 156.0),
        MarkerRelease::Edited
    );
    let r = p.markers().markers()[0].clone();
    assert_eq!((r.start, r.length), (2 * SR, 2 * SR));
}

#[test]
fn a_click_on_empty_space_locates_and_lets_the_markers_go() {
    let (mut p, mut v, a) = fx();
    p.add_marker(SR, "A", 0, 0);
    v.select_marker(0);
    let (g, _) = MarkerGesture::press(&a, &mut p, &mut v, 300.0, false, false, None, true);
    assert!(v.selected_markers().is_empty());
    assert_eq!(
        g.unwrap().release(&a, &mut p, &mut v, false),
        MarkerRelease::Locate(11 * SR / 2),
        "300 px is beat 10.7, on the beat grid 11 = 5.5 s"
    );
}

#[test]
fn a_flags_name_is_its_target_and_a_second_click_on_it_names_it() {
    let (mut p, mut v, a) = fx();
    p.add_marker(SR, "Verse", 0, 0); // a flag at 56 px; its name drawn from 68 px
    let press = |p: &mut Project, v: &mut ViewState, name: Option<i32>, plain: bool| {
        let (g, _) = MarkerGesture::press(&a, p, v, 90.0, false, false, name, plain);
        g.expect("a gesture").release(&a, p, v, false)
    };
    assert_eq!(a.marker_at(&p, &v, 90.0), None, "the name is past the flag");
    assert_eq!(
        a.marker_hit(&p, &v, 90.0, Some(0)),
        Some((0, MarkerZone::Flag)),
        "the lane says the press is on its name"
    );
    // The first click selects; the second names; a ⌘ click or one off the name does not.
    assert_eq!(press(&mut p, &mut v, Some(0), true), MarkerRelease::Nothing);
    assert_eq!(v.selected_markers(), [0]);
    assert_eq!(
        press(&mut p, &mut v, Some(0), true),
        MarkerRelease::Rename(0)
    );
    assert_eq!(
        press(&mut p, &mut v, Some(0), false),
        MarkerRelease::Nothing
    );
    assert_ne!(
        press(&mut p, &mut v, None, true),
        MarkerRelease::Rename(0),
        "off the name: empty space"
    );
}

#[test]
fn a_marker_taken_by_its_name_keeps_its_grip_and_a_twitch_is_a_click() {
    let (mut p, mut v, a) = fx();
    p.add_marker(SR, "Verse", 0, 0); // the flag at 56 px, the name from 68 px
    let drag = |p: &mut Project, v: &mut ViewState, to: f32| {
        let (g, _) = MarkerGesture::press(&a, p, v, 90.0, false, false, Some(0), true);
        let mut g = g.expect("a gesture");
        g.drag_to(&a, p, v, to, false);
        g.release(&a, p, v, false)
    };
    // A click's twitch: nothing moves, and the second one still names it.
    assert_eq!(drag(&mut p, &mut v, 91.0), MarkerRelease::Nothing);
    assert_eq!(
        p.markers().markers()[0].start,
        SR,
        "not pulled to the pointer"
    );
    assert_eq!(drag(&mut p, &mut v, 91.0), MarkerRelease::Rename(0));
    // A drag of 56 px (a second): the flag moves by that, not to where the name was grabbed.
    assert_eq!(drag(&mut p, &mut v, 146.0), MarkerRelease::Edited);
    assert_eq!(
        p.markers().markers()[0].start,
        2 * SR,
        "{:?}",
        p.markers().markers()[0]
    );
}
