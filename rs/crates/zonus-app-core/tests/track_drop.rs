//! A header drag's drop (`Tests_LaneWalk`'s drop cases): the gap a point means, where the track
//! lands in the project or in a named layout, and the folder a drop's depth puts it in.

use zonus_app_core::track_drop::*;
use zonus_app_core::track_layout::{LaneRow, TrackRows};
use zonus_box::Uuid;
use zonus_model::project::Project;
use zonus_model::track_layouts::{Entry, Layout, Scope};

fn project(names: &[&str]) -> Project {
    let mut p = Project::new();
    p.ensure_master_track();
    for n in names {
        p.add_track(n, Uuid::nil());
    }
    p
}

fn id(p: &Project, name: &str) -> Uuid {
    p.tracks()
        .into_iter()
        .find(|t| p.track_name(*t) == name)
        .unwrap()
}

fn order(p: &Project) -> String {
    p.tracks()
        .iter()
        .map(|t| p.track_name(*t))
        .collect::<Vec<_>>()
        .join(" ")
}

fn rows(p: &Project) -> String {
    let r = TrackRows::of(p);
    r.lanes(1.0, false)
        .iter()
        .map(|l| r.tracks[l.index].name.clone())
        .collect::<Vec<_>>()
        .join(" ")
}

/// A header drag's release onto `slot`, at the top level.
fn drop(p: &mut Project, name: &str, slot: usize) {
    let r = TrackRows::of(p);
    let lanes = r.lanes(1.0, false);
    let t = id(p, name);
    drop_track_at(p, &r, &lanes, t, slot, Uuid::nil());
}

fn layout(p: &Project, name: &str, entries: Vec<Entry>) -> Layout {
    let _ = p;
    Layout {
        scope: Scope::Arrangement,
        name: name.into(),
        entries,
    }
}

#[test]
fn a_point_means_the_gap_by_the_lanes_midpoints_never_above_the_pinned() {
    let lane = |i: usize, top: i32| LaneRow {
        index: i,
        row: i,
        top,
        height: 100,
        base: 100,
        small: false,
    };
    let r = [lane(0, 0), lane(1, 100), lane(2, 200)];
    assert_eq!(
        [40, 60, 140, 160, 500].map(|y| drop_slot_at_y(&r, y, 0)),
        [0, 1, 1, 2, 3]
    );
    assert_eq!(
        (drop_slot_at_y(&r, 0, 1), drop_slot_at_y(&r, 40, 1)),
        (1, 1)
    );
    assert_eq!([0, 2, 3].map(|s| slot_top(&r, s)), [0, 200, 300]);
    assert_eq!(
        drop_position(Some(0), Some(2), 3),
        1,
        "moving down: one less, it left first"
    );
    assert_eq!(drop_position(Some(2), Some(0), 3), 0);
    assert_eq!(drop_position(Some(0), None, 3), 2, "after the last");
}

#[test]
fn a_drop_moves_the_track_in_the_project_and_under_the_masters_lane_above_the_first() {
    let mut p = project(&["A", "B", "C"]);
    drop(&mut p, "C", 0);
    assert_eq!(order(&p), "Master C A B");
    drop(&mut p, "C", 3);
    assert_eq!(order(&p), "Master A B C");
    p.set_show_master_lane(true);
    drop(&mut p, "C", 1);
    assert_eq!(
        order(&p),
        "Master C A B",
        "slot 1 is under the master's lane"
    );
}

#[test]
fn under_a_named_layout_only_the_layouts_row_moves() {
    let mut p = project(&["A", "B", "C"]);
    let (a, b, c) = (id(&p, "A"), id(&p, "B"), id(&p, "C"));
    let t = |u| Entry::track(u, true, 0);
    let plain = layout(&p, "Plain", vec![t(a), t(b), t(c)]);
    p.save_track_layout(&plain);
    p.set_active_track_layout(Scope::Arrangement, "Plain");
    drop(&mut p, "C", 0);
    assert_eq!(
        (rows(&p).as_str(), order(&p).as_str()),
        ("C A B", "Master A B C")
    );
    let split = layout(
        &p,
        "Split",
        vec![t(a), Entry::separator("Drums", 0), t(b), t(c)],
    );
    p.save_track_layout(&split);
    p.set_active_track_layout(Scope::Arrangement, "Split");
    drop(&mut p, "A", 2);
    assert_eq!(rows(&p), "B A C", "a separator does not shift the drop");
}

#[test]
fn the_pointers_x_picks_the_depth_at_most_one_under_the_track_above() {
    let mut p = project(&["Band", "Bass", "Vox"]);
    let (band, bass, vox) = (id(&p, "Band"), id(&p, "Bass"), id(&p, "Vox"));
    p.move_track_to(bass, 2, band);
    let r = TrackRows::of(&p);
    let lanes = r.lanes(1.0, false);
    // Under Bass (the gap after it): x 0 is top level, 18 inside Band, 40 inside Bass -- one under
    // the track above at most, and Bass is no folder yet, so that is as deep as it goes.
    let y = lanes[1].top + lanes[1].height - 2;
    let (slot, d0) = drop_slot_and_depth(&r, &lanes, 0.0, y, vox);
    assert_eq!((slot, d0), (2, 0));
    assert_eq!(drop_slot_and_depth(&r, &lanes, 18.0, y, vox).1, 1);
    assert_eq!(
        drop_slot_and_depth(&r, &lanes, 200.0, y, vox).1,
        2,
        "Bass's depth plus one"
    );
    assert_eq!(parent_for_drop(&r, &lanes, slot, 0, vox), Uuid::nil());
    assert_eq!(parent_for_drop(&r, &lanes, slot, 1, vox), band);
    assert_eq!(parent_for_drop(&r, &lanes, slot, 2, vox), bass);
    drop_track_at(&mut p, &r, &lanes, vox, slot, band);
    assert_eq!(order(&p), "Master Band Bass Vox");
    assert_eq!(p.parent_of(vox), band, "Vox is in the folder now");
}
