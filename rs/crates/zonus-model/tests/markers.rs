//! `tests/Tests_Markers.cpp`: the marker list on the root -- add, move, remove, rename, colour,
//! regions, undo/redo, persistence, the old-project migration and next/previous navigation.

use zonus_model::marker_list::MarkerList;
use zonus_model::project::Project;
use zonus_model::schema::key;
use zonus_model::timeline::Marker;

fn m(start: i64, name: &str) -> Marker {
    Marker {
        start,
        length: 0,
        name: name.into(),
        colour: 0,
    }
}

fn names(p: &Project) -> Vec<String> {
    p.markers()
        .markers()
        .iter()
        .map(|x| x.name.clone())
        .collect()
}

#[test]
fn the_list_sorts_and_navigates() {
    let ml = MarkerList::new(vec![m(5000, "C"), m(1000, "A"), m(3000, "B")]);
    assert_eq!(ml.len(), 3);
    let n: Vec<&str> = ml.markers().iter().map(|x| x.name.as_str()).collect();
    assert_eq!(n, ["A", "B", "C"], "sorted by start");
    // index_after: the first start strictly after pos ("next marker")
    assert_eq!(
        [
            ml.index_after(0),
            ml.index_after(1000),
            ml.index_after(3000),
            ml.index_after(5000)
        ],
        [0, 1, 2, -1]
    );
    // index_before: the last start strictly before pos ("previous marker")
    assert_eq!(
        [
            ml.index_before(5000),
            ml.index_before(6000),
            ml.index_before(1000),
            ml.index_before(0)
        ],
        [1, 2, -1, -1]
    );
    let tie = MarkerList::new(vec![m(100, "first"), m(100, "second")]);
    assert!(
        tie.markers()[0].name == "first" && tie.markers()[1].name == "second",
        "equal starts keep their order"
    );
    assert_eq!(tie.suggest_name(), "Marker 3");
}

#[test]
fn add_undo_redo() {
    let mut p = Project::new();
    assert_eq!(p.markers().len(), 0, "a new project has no markers");
    assert_eq!(p.add_marker(2000, "Verse", 0, 0), 0);
    let l = p.markers();
    let x = &l.markers()[0];
    assert!(x.name == "Verse" && x.start == 2000 && !x.is_region());
    p.undo();
    assert_eq!(p.markers().len(), 0, "one step");
    p.redo();
    assert_eq!(p.markers().len(), 1);
}

#[test]
fn add_and_move_keep_the_list_sorted() {
    let mut p = Project::new();
    p.add_marker(2000, "Verse", 0, 0);
    assert_eq!(p.add_marker(1000, "Chorus", 0, 0), 0, "the insertion index");
    assert_eq!(names(&p), ["Chorus", "Verse"]);
    p.move_marker(0, 5000);
    assert_eq!(
        names(&p),
        ["Verse", "Chorus"],
        "a move past another re-sorts"
    );
    p.move_marker(0, -100);
    assert_eq!(p.markers().markers()[0].start, 0, "clamped to the origin");
    assert_eq!(p.add_marker(0, "Same", 0, 0), 1, "after an equal start");
}

#[test]
fn rename_and_colour() {
    let mut p = Project::new();
    p.add_marker(1000, "old", 0, 0);
    p.rename_marker(0, "  new\t");
    assert_eq!(p.markers().markers()[0].name, "new", "trimmed");
    let steps = p.graph().history_mark();
    p.rename_marker(0, "new");
    assert_eq!(
        p.graph().history_mark(),
        steps,
        "the same name writes nothing"
    );
    p.rename_marker(0, "   ");
    assert_eq!(p.markers().markers()[0].name, "", "empty is a bare flag");
    p.set_marker_colour(0, 0xff10_2030);
    assert_eq!(p.markers().markers()[0].colour, 0xff10_2030);
    p.undo();
    assert_eq!(p.markers().markers()[0].colour, 0);
}

#[test]
fn regions() {
    let mut p = Project::new();
    let r = p.add_marker(10000, "Bridge", 0, 4000) as usize;
    let l = p.markers();
    let reg = &l.markers()[r];
    assert!(reg.is_region() && reg.length == 4000 && reg.end() == 14000);
    p.set_marker_region(r as i32, 12000, 2000);
    let l = p.markers();
    let reg = &l.markers()[r];
    assert!(reg.start == 12000 && reg.length == 2000);
    p.set_marker_region(r as i32, -500, -500);
    let l = p.markers();
    let reg = &l.markers()[r];
    assert!(reg.start == 0 && reg.length == 0, "clamped");
}

#[test]
fn remove_one_and_many() {
    let mut p = Project::new();
    for (s, n) in [(1000, "A"), (2000, "B"), (3000, "C")] {
        p.add_marker(s, n, 0, 0);
    }
    p.remove_marker(1);
    assert_eq!(names(&p), ["A", "C"]);

    let mut p2 = Project::new();
    for (s, n) in [(1000, "A"), (2000, "B"), (3000, "C"), (4000, "D")] {
        p2.add_marker(s, n, 0, 0);
    }
    p2.remove_markers(&[0, 2]);
    assert_eq!(names(&p2), ["B", "D"]);
    p2.undo();
    assert_eq!(p2.markers().len(), 4, "one step");
    let steps = p2.graph().history_mark();
    p2.remove_markers(&[99]);
    assert!(
        p2.markers().len() == 4 && p2.graph().history_mark() == steps,
        "no valid index, no step"
    );
}

#[test]
fn move_many() {
    let mut p = Project::new();
    for (s, n) in [(1000, "A"), (2000, "B"), (3000, "C")] {
        p.add_marker(s, n, 0, 0);
    }
    p.move_markers(&[0, 2, 7], -1500);
    let starts: Vec<i64> = p.markers().markers().iter().map(|x| x.start).collect();
    assert_eq!(starts, [0, 1500, 2000], "clamped, re-sorted");
    assert_eq!(names(&p), ["A", "C", "B"]);
}

#[test]
fn markers_persist_and_old_projects_have_none() {
    let mut p = Project::new();
    p.add_marker(48000, "Intro", 0xff10_2030, 0);
    p.add_marker(96000, "Chorus", 0, 24000);
    let mut p2 = Project::new();
    assert!(p2.load_graph_from_value(&p.graph().to_value()));
    let l = p2.markers();
    let x = &l.markers()[0];
    assert!(
        x.name == "Intro" && x.start == 48000 && x.colour == 0xff10_2030 && !x.is_region(),
        "{x:?}"
    );
    let y = &l.markers()[1];
    assert!(
        y.name == "Chorus" && y.start == 96000 && y.length == 24000,
        "{y:?}"
    );

    let mut p3 = Project::new();
    p3.add_marker(1000, "A", 0, 0);
    let root = p3.root();
    p3.graph_mut()
        .set(root, key::MARKERS, zonus_box::Value::Void);
    assert_eq!(p3.markers().len(), 0, "no key, no markers");
}

#[test]
fn markers_follow_the_engine_rate() {
    // Stored in seconds, so a marker names the same moment at any rate.
    let mut p = Project::new();
    let rate = p.time_conv().rate();
    p.add_marker(rate as i64, "one second", 0, 0);
    p.prepare_for_engine(rate * 2.0);
    assert_eq!(p.markers().markers()[0].start, (rate * 2.0) as i64);
}
