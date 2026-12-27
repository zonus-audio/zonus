//! The box-level half of the C++ `tests/Tests_BoxGraph.cpp` (`runBoxGraphTests`,
//! `runBoxGraphHistoryTests` and the change-announcement checks). The parts that go through
//! `model::schema` or `model::Project` are ported with those (P1 steps 2 and 4).
//!
//! Where the C++ test used `schema::createRoot` / `schema::addTrack` only to have boxes to edit, the
//! same shape is built here from raw boxes: a root box whose `tracks` array holds the track ids.

use std::cell::Cell;
use std::rc::Rc;

use zonus_box::{
    BoxGraph, Change, ChangeDispatcher, ChangeKind, MAX_UNDO_DEPTH, Uuid, Value, uuid_to_string,
};

/// A track box under `root`, created and linked in ONE undoable step, as `schema::addTrack` does.
fn add_track(g: &mut BoxGraph, root: Uuid, name: &str) -> Uuid {
    g.transaction(|g| {
        let t = g.create_box("Track");
        g.set(t, "name", name);
        g.set(t, "gain", 1.0);
        let mut ids: Vec<Value> = g
            .get_box(root)
            .unwrap()
            .get("tracks")
            .as_array()
            .unwrap_or(&[])
            .to_vec();
        ids.push(uuid_to_string(t).into());
        g.set(root, "tracks", ids);
        t
    })
}

fn track_ids(g: &BoxGraph, root: Uuid) -> usize {
    g.get_box(root)
        .unwrap()
        .get("tracks")
        .as_array()
        .map_or(0, <[Value]>::len)
}

fn gain(g: &BoxGraph, id: Uuid) -> f64 {
    g.get_box(id).unwrap().get("gain").to_double()
}

#[test]
fn edits_undo_redo_and_serialization() {
    let mut g = BoxGraph::new();
    let root = g.create_box("Root");
    g.set(root, "tempo", 128.0);
    assert_eq!(
        g.get_box(root).unwrap().get("tempo").to_double(),
        128.0,
        "root tempo stored"
    );
    assert_eq!(g.num_boxes(), 1);

    let t1 = add_track(&mut g, root, "Drums");
    assert_eq!(track_ids(&g, root), 1, "track linked under root");

    g.set(t1, "gain", 0.5);
    assert_eq!(gain(&g, t1), 0.5, "track gain set");
    g.undo();
    assert_eq!(gain(&g, t1), 1.0, "undo restores gain");
    g.redo();
    assert_eq!(gain(&g, t1), 0.5, "redo reapplies gain");

    // Undo of the add-track transaction is atomic: removes the box AND unlinks it.
    g.undo();
    g.undo();
    assert!(
        g.get_box(t1).is_none(),
        "undo addTrack removes the track box"
    );
    assert_eq!(track_ids(&g, root), 0, "undo addTrack unlinks from root");
    g.redo();
    assert!(g.get_box(t1).is_some(), "redo addTrack restores the box");
    assert_eq!(track_ids(&g, root), 1, "redo addTrack relinks");
    g.redo();

    let text = g.write_to_string();
    let mut g2 = BoxGraph::new();
    assert!(g2.read_from_str(&text), "graph deserializes");
    assert_eq!(g2.num_boxes(), g.num_boxes(), "box count round-trips");
    assert_eq!(
        g2.get_box(root).unwrap().get("tempo").to_double(),
        128.0,
        "root tempo round-trips"
    );
    assert_eq!(track_ids(&g2, root), 1, "track link round-trips");
    assert_eq!(gain(&g2, t1), 0.5, "track gain round-trips");
}

/// The single notification each step queued, failing loudly if there was not exactly one.
fn only(g: &mut BoxGraph) -> Vec<Change> {
    let mut n = g.take_notifications();
    assert_eq!(n.len(), 1, "one notification, got {n:?}");
    n.remove(0).changes
}

#[test]
fn granular_notifications() {
    let mut g = BoxGraph::new();

    let b = g.create_box("track");
    let last = only(&mut g);
    assert!(
        last.len() == 1 && last[0].kind == ChangeKind::Create && last[0].box_id == b,
        "create change carries the box id: {last:?}"
    );

    g.set(b, "gain", 0.5);
    let last = only(&mut g);
    assert!(
        last.len() == 1 && last[0].kind == ChangeKind::Set && &*last[0].key == "gain",
        "set change carries box id + key: {last:?}"
    );

    g.begin_transaction();
    g.set(b, "gain", 0.25);
    g.set(b, "pan", -0.3);
    assert!(
        !g.has_notifications(),
        "an open transaction holds its notification back"
    );
    g.commit_transaction();
    let last = only(&mut g);
    assert!(
        last.len() == 2 && &*last[0].key == "gain" && &*last[1].key == "pan",
        "a transaction groups both sets in order: {last:?}"
    );

    // NESTED transactions collapse into the outer one. Every "one undo step" method in Project
    // opens its own, so a step built out of several of them used to have the first inner commit
    // close the outer step and throw away everything before it.
    g.set(b, "gain", 1.0);
    g.set(b, "pan", 0.0);
    g.begin_transaction();
    g.set(b, "gain", 0.1);
    g.begin_transaction();
    g.set(b, "pan", 0.2);
    g.commit_transaction(); // must NOT close the outer step
    g.set(b, "gain", 0.3); // recorded, and would be lost if it had
    g.commit_transaction();
    let (gn, pn) = (gain(&g, b), g.get_box(b).unwrap().get("pan").to_double());
    assert!(
        gn == 0.3 && pn == 0.2,
        "nested: the edits land, gain={gn} pan={pn}"
    );
    g.undo();
    let (gn, pn) = (gain(&g, b), g.get_box(b).unwrap().get("pan").to_double());
    assert_eq!(
        gn, 1.0,
        "nested: ONE undo takes the whole group back, gain={gn}"
    );
    assert_eq!(
        pn, 0.0,
        "nested: including what came after the inner commit, pan={pn}"
    );
    g.redo();
    assert_eq!(gain(&g, b), 0.3, "nested: one redo restores all of it");

    // An unbalanced commit is ignored rather than closing a step nobody opened.
    g.commit_transaction();
    g.set(b, "gain", 0.7);
    g.undo();
    assert_eq!(
        gain(&g, b),
        0.3,
        "a stray commit does not swallow the next edit, gain={}",
        gain(&g, b)
    );
    g.redo();

    g.transaction(|g| {
        g.set(b, "gain", 0.25);
        g.set(b, "pan", -0.3);
    });
    g.take_notifications();

    g.undo();
    let last = only(&mut g);
    assert!(
        last.len() == 2 && last.iter().all(|c| c.kind == ChangeKind::Set),
        "undo re-emits the set group: {last:?}"
    );
    g.redo();
    assert_eq!(only(&mut g).len(), 2, "redo re-emits the set group");

    g.delete_box(b);
    let last = only(&mut g);
    assert!(
        last.len() == 1 && last[0].kind == ChangeKind::Delete && last[0].box_id == b,
        "delete change"
    );
    g.undo();
    let last = only(&mut g);
    assert!(
        last.len() == 1 && last[0].kind == ChangeKind::Create && last[0].box_id == b,
        "undo delete flips to create: {last:?}"
    );

    // A load announces a single reset so listeners rebind from scratch.
    let text = g.write_to_string();
    let mut g3 = BoxGraph::new();
    assert!(g3.read_from_str(&text), "graph deserializes");
    let rst = only(&mut g3);
    assert!(
        rst.len() == 1 && rst[0].kind == ChangeKind::Reset,
        "load emits a single reset: {rst:?}"
    );
}

#[test]
fn a_set_that_changes_nothing_is_not_an_edit() {
    let mut g = BoxGraph::new();
    let b = g.create_box("Track");
    g.set(b, "gain", 0.5);
    g.take_notifications();
    let mark = g.history_mark();
    assert!(
        !g.set(b, "gain", 0.5),
        "the same value again records nothing"
    );
    assert!(
        !g.has_notifications() && g.history_mark() == mark,
        "no step, no notification"
    );
    assert!(
        g.set(b, "gain", 1),
        "1 is not 1.0: an Int replaces a Double"
    );
    assert!(g.set(b, "gain", 1.0), "and back");
}

#[test]
fn every_change_of_a_transaction_is_announced() {
    // The arrangement skips its repaint when nothing it draws was among the changes. A list that
    // reports fewer changes than happened is a repaint that does not happen and a stale picture.
    let mut g = BoxGraph::new();
    let root = g.create_box("Root");
    let t1 = add_track(&mut g, root, "Drums");
    let t2 = add_track(&mut g, root, "Bass");
    g.take_notifications();

    g.set(t1, "soloed", true);
    let seen = only(&mut g);
    assert!(
        seen.len() == 1 && seen[0].box_id == t1 && &*seen[0].key == "soloed",
        "{seen:?}"
    );

    g.transaction(|g| {
        g.set(t1, "soloed", false);
        g.set(t2, "soloed", true);
        g.set(t2, "name", "Bass gtr");
    });
    let seen = only(&mut g);
    assert_eq!(seen.len(), 3, "all three changes are announced: {seen:?}");
    assert!(
        seen.iter().any(|c| &*c.key == "name" && c.box_id == t2),
        "including the one a solo filter would NOT ignore"
    );

    g.undo();
    assert_eq!(
        only(&mut g).len(),
        3,
        "undo announces the same three changes"
    );
}

#[test]
fn change_dispatcher_filters_and_multicasts() {
    let disp = ChangeDispatcher::new();
    let (box_a, box_b) = (Uuid::new_v4(), Uuid::new_v4());
    let counter = || Rc::new(Cell::new(0));
    let (prop, bx, reset, any) = (counter(), counter(), counter(), counter());
    let bump = |c: &Rc<Cell<i32>>| {
        let c = c.clone();
        move || c.set(c.get() + 1)
    };

    let mut sub_prop = disp.on_property(box_a, "gain", bump(&prop));
    let _sub_box = disp.on_box(box_a, bump(&bx));
    let _sub_reset = disp.on_reset(bump(&reset));
    let _sub_any = disp.on_any(bump(&any));
    assert_eq!(disp.num_listeners(), 4);

    let counts = || (prop.get(), bx.get(), reset.get(), any.get());
    disp.dispatch(&[Change::new(ChangeKind::Set, box_a, "gain")]);
    assert_eq!(
        counts(),
        (1, 1, 0, 1),
        "property set hits property + box + any"
    );
    disp.dispatch(&[Change::new(ChangeKind::Set, box_a, "pan")]);
    assert_eq!(
        counts(),
        (1, 2, 0, 2),
        "other key skips the property listener"
    );
    disp.dispatch(&[Change::new(ChangeKind::Set, box_b, "gain")]);
    assert_eq!(
        counts(),
        (1, 2, 0, 3),
        "change on another box only hits on_any"
    );
    disp.dispatch(&[Change::reset()]);
    assert_eq!(
        counts(),
        (1, 2, 1, 4),
        "reset spares property and box listeners"
    );
    disp.dispatch(&[Change::new(ChangeKind::Create, box_a, "")]);
    assert_eq!(bx.get(), 3, "create hits the box listener");

    sub_prop.reset();
    assert_eq!(
        disp.num_listeners(),
        3,
        "reset() unregisters the subscription"
    );
    disp.dispatch(&[Change::new(ChangeKind::Set, box_a, "gain")]);
    assert_eq!(prop.get(), 1, "no delivery after unsubscribe");

    drop(_sub_any);
    assert_eq!(
        disp.num_listeners(),
        2,
        "dropping a subscription unregisters it"
    );
}

#[test]
fn view_property_is_saved_and_announced_but_not_undoable() {
    let mut g = BoxGraph::new();
    let b = g.create_box("root");
    g.take_notifications();
    let undo_before = g.can_undo();
    let mark = g.history_mark();

    g.set_view_property(b, "viewZoomX", 2.0);
    assert_eq!(
        g.get_box(b).unwrap().get("viewZoomX").to_double(),
        2.0,
        "stored"
    );
    let n = g.take_notifications();
    assert!(
        n.len() == 1 && !n[0].coarse,
        "granular only, no coarse change: {n:?}"
    );
    assert!(
        g.can_undo() == undo_before && g.history_mark() == mark,
        "no undo step"
    );
    g.set_view_property(b, "viewZoomX", 2.0);
    assert!(
        !g.has_notifications(),
        "the same value again announces nothing"
    );

    let mut g2 = BoxGraph::new();
    assert!(g2.read_from_str(&g.write_to_string()));
    assert_eq!(
        g2.get_box(b).unwrap().get("viewZoomX").to_double(),
        2.0,
        "view state round-trips"
    );
}

#[test]
fn merge_history_folds_steps_since_a_mark() {
    let mut g = BoxGraph::new();
    let b = g.create_box("Track");
    let mark = g.history_mark();
    g.set(b, "a", 1);
    g.set(b, "b", 2);
    g.set(b, "c", 3);
    assert!(g.merge_history_since(mark));
    g.undo();
    let bx = g.get_box(b).unwrap();
    assert!(
        bx.get("a").is_void() && bx.get("c").is_void(),
        "one undo takes the whole run back"
    );
    assert!(
        g.can_undo(),
        "and only the run: the create is still there to undo"
    );

    // Anything but new commits since the mark refuses.
    g.redo();
    let mark = g.history_mark();
    g.set(b, "a", 5);
    g.undo();
    g.set(b, "a", 6);
    assert!(
        !g.merge_history_since(mark),
        "an undo since the mark refuses the merge"
    );
}

/// A graph with a history worth keeping: two boxes, property edits, and a delete.
fn build(g: &mut BoxGraph) -> (Uuid, Uuid) {
    let a = g.create_box("Track");
    let b = g.create_box("AudioClip");
    g.set(a, "name", "Drums");
    g.set(a, "gain", 0.5);
    g.set(b, "name", "take 1");
    g.delete_box(b);
    (a, b)
}

#[test]
fn history_outlives_the_process() {
    let mut g = BoxGraph::new();
    let (_, b) = build(&mut g);
    assert!(g.can_undo());
    let before = g.fingerprint();

    let graph_v = g.to_value();
    let hist_v = g.history_to_value();

    let mut reloaded = BoxGraph::new();
    assert!(reloaded.from_value(&graph_v), "the graph reloads");
    assert!(!reloaded.can_undo(), "and arrives with no history");
    assert_eq!(reloaded.fingerprint(), before, "with the same fingerprint");
    assert!(
        reloaded.history_from_value(&hist_v),
        "the history loads onto it"
    );
    assert!(reloaded.can_undo());

    // THE claim: undo after a reload has to do what undo before it did.
    g.undo();
    reloaded.undo();
    assert_eq!(
        g.fingerprint(),
        reloaded.fingerprint(),
        "one undo lands both in the same state"
    );
    let restored = reloaded.get_box(b).expect("it really undid the delete");
    assert_eq!(
        restored.get("name").to_text(),
        "take 1",
        "with what the box held"
    );

    g.redo();
    reloaded.redo();
    assert_eq!(
        g.fingerprint(),
        reloaded.fingerprint(),
        "and redo agrees as well"
    );
}

#[test]
fn a_history_is_refused_unless_it_fits() {
    let mut g = BoxGraph::new();
    build(&mut g);
    let hist_v = g.history_to_value();

    let mut other = BoxGraph::new();
    let (x, _) = build(&mut other);
    other.set(x, "name", "Bass"); // one edit further on than the history knows about
    let other_mark = other.history_mark();
    assert!(
        !other.history_from_value(&hist_v),
        "a history recorded against a different state is refused"
    );
    assert_eq!(
        other.history_mark(),
        other_mark,
        "and nothing was installed"
    );

    let mut empty = BoxGraph::new();
    assert!(
        !empty.history_from_value(&hist_v),
        "so is one for a completely different project"
    );
    assert!(!empty.history_from_value(&Value::Void), "and so is rubbish");
    assert!(
        !empty.can_undo(),
        "leaving it with no history rather than half of one"
    );
}

#[test]
fn the_written_log_is_capped() {
    let mut deep = BoxGraph::new();
    let b = deep.create_box("Track");
    let total = MAX_UNDO_DEPTH + 50;
    for i in 0..total as i32 {
        deep.set(b, "n", i);
    }
    let v = deep.history_to_value();
    let kept = v.get("undo").as_array().map_or(0, <[Value]>::len);
    assert_eq!(
        kept, MAX_UNDO_DEPTH,
        "keeps the most recent {MAX_UNDO_DEPTH} transactions ({kept})"
    );

    // The oldest are the ones dropped.
    let mut re = BoxGraph::new();
    assert!(
        re.from_value(&deep.to_value()) && re.history_from_value(&v),
        "and it reloads"
    );
    for _ in 0..MAX_UNDO_DEPTH {
        re.undo();
    }
    let n = re.get_box(b).unwrap().get("n").to_int();
    assert_eq!(
        n, 49,
        "undoing all of it walks back to where the cap cut in ({n})"
    );
}

#[test]
fn undoing_the_first_set_of_a_key_removes_the_key() {
    // C++ left the key behind holding null; that made an undo not byte for byte.
    let mut g = BoxGraph::new();
    let b = g.create_box("Track");
    g.set(b, "x", 1);
    g.undo();
    assert_eq!(g.get_box(b).unwrap().properties().count(), 0);
}

#[test]
fn slots_are_reused_once_nothing_refers_to_them() {
    let mut g = BoxGraph::new();
    for _ in 0..100 {
        let b = g.create_box("Clip");
        g.undo();
        // The undone create sits on the redo stack until the next edit discards it.
        let keep = g.create_box("Keep");
        g.delete_box(keep);
        assert!(g.get_box(b).is_none());
    }
    g.clear_history();
    assert_eq!(g.num_boxes(), 0);
    assert_eq!(
        g.live_slot_count(),
        0,
        "nothing is left once the history is cleared"
    );
}

/// A key a file carries as `null` reads as absent, and is still written and fingerprinted as
/// `null`.
#[test]
fn a_null_key_from_a_file_reads_as_absent_and_is_still_written() {
    let mut g = BoxGraph::new();
    let b = g.create_box("Track");
    g.set(b, "masterSend", Value::Void);
    let bx = g.get_box(b).unwrap();
    let read = (
        bx.has("masterSend"),
        bx.get_ref("masterSend").is_some(),
        bx.get("masterSend").is_void(),
    );
    assert_eq!(read, (false, false, true), "absent to every reader");
    let text = zonus_box::json::to_string(&g.to_value(), zonus_box::json::Spacing::Compact);
    assert!(text.contains("\"masterSend\":null"), "{text}");
    let mut back = BoxGraph::new();
    assert!(back.from_value(&zonus_box::json::parse(&text).unwrap()));
    assert!(!back.get_box(b).unwrap().has("masterSend"));
    assert_eq!(back.fingerprint(), g.fingerprint(), "the same contents");
}

/// Undoing the first set of a key takes the key away again: the document is byte for byte what it
/// was, in the process and after the history went through a save and a load.
#[test]
fn undoing_the_first_set_of_a_key_removes_it() {
    let mut g = BoxGraph::new();
    let a = g.create_box("Track");
    g.set(a, "name", "Drums");
    let before = g.write_to_string();

    g.set(a, "colour", 7);
    assert_ne!(g.write_to_string(), before);
    g.undo();
    assert_eq!(
        g.write_to_string(),
        before,
        "no `colour: null` is left behind"
    );
    assert!(
        !g.get_box(a)
            .unwrap()
            .properties()
            .any(|(k, _)| k == "colour")
    );
    g.redo();
    assert_eq!(g.get_box(a).unwrap().get("colour").to_int(), 7);

    // The same through a saved history.
    let mut reloaded = BoxGraph::new();
    assert!(reloaded.from_value(&g.to_value()));
    assert!(reloaded.history_from_value(&g.history_to_value()));
    reloaded.undo();
    assert_eq!(reloaded.write_to_string(), before);
}

/// A transaction taken back leaves no trace: the document byte for byte, view properties and their
/// order against the edits included, both stacks, the announcements and the revision.
#[test]
fn a_rolled_back_transaction_leaves_no_trace() {
    let mut g = BoxGraph::new();
    let a = g.create_box("Track");
    g.set(a, "name", "Drums");
    g.set_view_property(a, "height", 40);
    g.set(a, "colour", 7);
    g.undo();
    let before = g.write_to_string();
    let (steps, mark) = (g.history_steps(), g.history_mark());
    let (view, slots) = (g.view_revision(), g.live_slot_count());
    let syncs = g.sync_count();
    g.take_notifications();

    g.begin_transaction();
    let b = g.create_box("Track");
    g.set_view_property(b, "height", 1);
    g.set(a, "name", "Bass");
    g.set_view_property(a, "name", "Seen");
    g.begin_transaction();
    g.set(a, "name", "Keys");
    g.set_view_property(a, "zoom", 2);
    g.set_view_property(a, "height", 80);
    g.commit_transaction();
    g.delete_box(a);
    g.rollback_transaction();

    assert!(!g.is_in_transaction());
    assert_eq!(g.write_to_string(), before);
    assert_eq!((g.history_steps(), g.history_mark()), (steps, mark));
    assert_eq!((g.view_revision(), g.live_slot_count()), (view, slots));
    assert!(!g.has_notifications());
    assert_ne!(g.sync_count(), syncs, "caches filled meanwhile are dropped");
    g.redo();
    assert_eq!(g.get_box(a).unwrap().get("colour").to_int(), 7);

    g.rollback_transaction();
    assert!(g.get_box(a).unwrap().has("colour"), "nothing was open");
}
