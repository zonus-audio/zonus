//! Comp groups in the document. The whole-document check is the operations oracle
//! (`rs/tools/oracle/scripts/comps-*.json` against C++); these pin the rules a reader of the code
//! asks about first.

use zonus_box::Uuid;
use zonus_model::project::Project;
use zonus_model::schema::key;
use zonus_model::timeline::{CompSegment, segments_for_region};

fn seg(from: i64, to: i64, lane: i32) -> CompSegment {
    CompSegment { from, to, lane }
}

#[test]
fn a_region_is_retiled_with_gaps_filled_by_the_active_take() {
    let segs = [seg(10, 20, 1), seg(30, 40, 2)];
    assert_eq!(
        segments_for_region(&segs, 0, 50, 0),
        [
            seg(0, 10, 0),
            seg(10, 20, 1),
            seg(20, 30, 0),
            seg(30, 40, 2),
            seg(40, 50, 0)
        ]
    );
    assert_eq!(
        segments_for_region(&segs, 15, 35, 9),
        [seg(15, 20, 1), seg(20, 30, 9), seg(30, 35, 2)],
        "clipped to the window"
    );
    assert!(
        segments_for_region(&[], 0, 50, 0).is_empty(),
        "an empty map stays empty"
    );
}

#[test]
fn the_last_comp_cannot_be_removed_and_a_new_one_inherits_the_crossfade() {
    let mut p = Project::new();
    let t = p.add_track("V", Uuid::nil());
    let cg = p.add_comp_group(t, 0, 48000);
    assert_eq!(p.comps(cg).len(), 1);
    assert_eq!(p.comp_xfade(cg), 480, "10 ms at 48 kHz, the default");
    p.set_comp_xfade(cg, 123);
    let b = p.add_comp(cg, "B");
    assert_eq!(
        (b, p.active_comp(cg), p.comp_xfade(cg)),
        (1, 1, 123),
        "active, with A's crossfade"
    );
    p.remove_comp(cg, 0);
    p.remove_comp(cg, 0);
    assert_eq!(p.comps(cg).len(), 1, "the last comp stays");
}

#[test]
fn removing_a_take_compacts_the_lanes_and_drops_its_parts() {
    let mut p = Project::new();
    let t = p.add_track("V", Uuid::nil());
    let cg = p.add_comp_group(t, 0, 1000);
    let k0 = p.add_take(cg, "/a.wav", 0, 1000, "a", -1);
    let k1 = p.add_take(cg, "/b.wav", 0, 1000, "b", -1);
    let k2 = p.add_take(cg, "/c.wav", 0, 1000, "c", -1);
    p.set_comp_segments(cg, &[seg(0, 300, 0), seg(300, 600, 1), seg(600, 1000, 2)]);
    p.set_active_take(cg, 2);
    p.remove_take(cg, k1);
    let lane = |p: &Project, k| p.graph().get_box(k).unwrap().get(key::TAKE_LANE).to_int();
    assert_eq!((lane(&p, k0), lane(&p, k2)), (0, 1), "no hole is left");
    assert_eq!(
        p.comp_segments(cg),
        [seg(0, 300, 0), seg(600, 1000, 1)],
        "the removed lane's part is gone"
    );
    assert_eq!(p.active_take(cg), 1, "the active take follows its lane");
    p.undo();
    assert_eq!(p.take_ids(cg).len(), 3, "one undo step");
}

#[test]
fn a_split_leaves_two_usable_halves_or_refuses() {
    let mut p = Project::new();
    let t = p.add_track("V", Uuid::nil());
    let cg = p.add_comp_group(t, 0, 1000);
    assert!(p.split_comp(cg, 30).is_nil(), "too close to the edge");
    let right = p.split_comp(cg, 400);
    assert!(!right.is_nil());
    assert_eq!(p.comp_group_ids(t), [cg, right]);
    p.undo();
    assert_eq!(p.comp_group_ids(t), [cg], "one undo step");
}

/// A comp's stored name (C++ `getCompName`): what it was called, empty to show its letter, and
/// empty past the last comp; renaming to the same name is no edit.
#[test]
fn a_comp_name_reads_back_and_empty_means_its_letter() {
    let mut p = Project::new();
    let t = p.add_track("V", Uuid::nil());
    let cg = p.add_comp_group(t, 0, 48000);
    p.add_comp(cg, "Chorus take");
    p.set_comp_name(cg, 0, "  Verse  ");
    let names = [0, 1, 2, -1].map(|i| p.comp_name(cg, i));
    assert_eq!(
        names,
        [
            "Verse".to_string(),
            "Chorus take".into(),
            String::new(),
            String::new()
        ],
        "trimmed, stored, and nothing past the end"
    );
    p.set_comp_name(cg, 0, "");
    assert_eq!(p.comp_name(cg, 0), "", "back to its letter");
}
