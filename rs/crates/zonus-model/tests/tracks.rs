//! Tracks in the document: the C++ `Tests_MasterFirst`, the model half of `Tests_TrackGroups` and
//! the "track ops" of `Tests_TracksProject`.
//!
//! Where C++ addressed a track by its runtime id and read the runtime `engine::Track`, these address
//! it by its box id and read the box: P1 has no runtime. Left for later, with a reason: sends and
//! hardware outputs refused for a VCA (with sends), freeze (P2), what a VCA fader does to the sound
//! (`vcaContributionOf`, P2), the fader mark (UI), duplicate (with FX chains), collapse heights (UI).

use zonus_box::{Uuid, Value};
use zonus_model::project::Project;
use zonus_model::schema::key;
use zonus_model::timeline::NONE_SENTINEL;

fn names(p: &Project) -> Vec<String> {
    p.tracks().iter().map(|t| p.track_name(*t)).collect()
}

fn index_of(p: &Project, id: Uuid) -> Option<usize> {
    p.tracks().iter().position(|t| *t == id)
}

fn masters_on_box(p: &Project, id: Uuid) -> Vec<String> {
    let b = p.graph().get_box(id).unwrap();
    b.get(key::VCA_MASTERS)
        .as_array()
        .unwrap_or(&[])
        .iter()
        .map(Value::to_text)
        .collect()
}

// --- the master is track 0, always -----------------------------------------------------------

#[test]
fn a_master_created_after_tracks_goes_above_them_and_is_not_undoable() {
    let mut p = Project::new();
    p.add_track("A", Uuid::nil());
    p.add_track("B", Uuid::nil());
    p.ensure_master_track();
    let m = p.master_track().expect("a master");
    assert_eq!(index_of(&p, m), Some(0), "{:?}", names(&p));
    assert!(
        !p.graph().can_undo(),
        "creating it is setup, not an undoable edit"
    );
}

#[test]
fn nothing_moves_above_the_master_and_it_does_not_move() {
    let mut p = Project::new();
    p.ensure_master_track();
    let a = p.add_track("A", Uuid::nil());
    let b = p.add_track("B", Uuid::nil());
    let m = p.master_track().unwrap();

    p.move_track(a, 0);
    assert_eq!(
        (index_of(&p, m), index_of(&p, a)),
        (Some(0), Some(1)),
        "{:?}",
        names(&p)
    );
    p.move_track(m, 2);
    assert_eq!(
        index_of(&p, m),
        Some(0),
        "the master itself does not move: {:?}",
        names(&p)
    );
    p.move_track_to(b, 0, Uuid::nil());
    assert_eq!(
        (index_of(&p, m), index_of(&p, b)),
        (Some(0), Some(1)),
        "a drag to the top lands under it"
    );
    p.move_track(b, 2);
    assert_eq!(
        index_of(&p, b),
        Some(2),
        "ordinary moves below it still work: {:?}",
        names(&p)
    );
}

#[test]
fn an_older_project_with_its_master_last_is_put_right_on_open() {
    let mut seed = Project::new();
    seed.ensure_master_track();
    seed.add_track("A", Uuid::nil());
    seed.add_track("B", Uuid::nil());
    let master = zonus_box::uuid_to_string(seed.master_track().unwrap());

    // The saved document with the master's id moved to the end of the track list.
    let doc = seed.graph().to_value();
    let boxes: Value = doc
        .get("boxes")
        .as_array()
        .unwrap()
        .iter()
        .map(|bv| {
            if bv.get("type").as_str() != Some("Root") {
                return bv.clone();
            }
            let mut ids: Vec<Value> = bv
                .get("props")
                .get(key::TRACKS)
                .as_array()
                .unwrap()
                .to_vec();
            assert_eq!(
                ids[0].to_text(),
                master,
                "fixture: the master is first before"
            );
            let m = ids.remove(0);
            ids.push(m);
            let props = bv
                .get("props")
                .as_object()
                .unwrap()
                .clone()
                .with(key::TRACKS, ids);
            bv.as_object().unwrap().clone().with("props", props).into()
        })
        .collect();
    let doc: Value = doc.as_object().unwrap().clone().with("boxes", boxes).into();

    let mut p = Project::new();
    assert!(p.load_graph_from_value(&doc));
    assert_eq!(
        index_of(&p, p.master_track().unwrap()),
        Some(2),
        "with the master last, as saved"
    );
    p.ensure_master_track(); // what opening a project runs
    assert_eq!(
        names(&p),
        ["Master", "A", "B"],
        "the master first, the others in their own order"
    );
    assert!(
        !p.graph().can_undo(),
        "the move is setup, not something Ctrl-Z takes back"
    );
}

// --- VCA groups --------------------------------------------------------------------------------

#[test]
fn a_vca_is_a_track_that_carries_no_audio() {
    let mut p = Project::new();
    let drums = p.add_track("Drums", Uuid::nil());
    let vca = p.add_vca_track("Drum VCA");
    let c = p.caps(vca).unwrap();
    assert!(c.is_vca() && !c.carries_audio());
    assert!(p.caps(drums).unwrap().carries_audio());
    assert!(
        !p.graph()
            .get_box(vca)
            .unwrap()
            .get(key::MASTER_SEND)
            .to_bool(),
        "a VCA feeds nothing"
    );
    assert!(
        !c.allows_clips()
            && !c.allows_fx()
            && !c.allows_sends()
            && !c.allows_arm()
            && !c.allows_pan()
    );
    assert!(
        !c.can_have_parent() && c.can_be_deleted() && c.allows_solo(),
        "solo is how you solo the group"
    );
    assert!(
        p.graph()
            .get_box(vca)
            .unwrap()
            .get(key::FX_TREES)
            .as_array()
            .unwrap()
            .is_empty(),
        "no default FX tree: an insert section it may not fill"
    );

    // Naming runs on two series, so neither leaves gaps in the other.
    let t1 = p.add_track("", Uuid::nil());
    let v1 = p.add_vca_track("");
    let t2 = p.add_track("", Uuid::nil());
    assert_eq!(
        (p.track_name(t1), p.track_name(v1), p.track_name(t2)),
        ("Track 1".into(), "VCA 1".into(), "Track 2".into())
    );
}

#[test]
fn vca_membership_assign_query_remove() {
    let mut p = Project::new();
    let kick = p.add_track("Kick", Uuid::nil());
    let snare = p.add_track("Snare", Uuid::nil());
    let bass = p.add_track("Bass", Uuid::nil());
    let vca = p.add_vca_track("Drum VCA");
    p.assign_to_vca(kick, vca);
    p.assign_to_vca(snare, vca);
    assert_eq!(p.vca_masters_of(kick), [vca]);
    assert!(p.vca_masters_of(bass).is_empty());
    assert_eq!(
        p.vca_members_of(vca),
        [kick, snare],
        "the reverse query is a scan, in track order"
    );
    assert!(
        p.vca_members_of(kick).is_empty(),
        "an ordinary track has no members"
    );

    p.assign_to_vca(kick, vca);
    assert_eq!(
        masters_on_box(&p, kick).len(),
        1,
        "assigning twice does not duplicate"
    );
    p.remove_from_vca(kick, vca);
    assert!(p.vca_masters_of(kick).is_empty() && p.vca_members_of(vca) == [snare]);
    let mark = p.graph().history_mark();
    p.remove_from_vca(kick, vca);
    assert_eq!(
        p.graph().history_mark(),
        mark,
        "removing what is not there changes nothing"
    );
}

#[test]
fn vca_overlap_and_nesting_are_allowed() {
    let mut p = Project::new();
    let snare = p.add_track("Snare", Uuid::nil());
    let drums = p.add_vca_track("Drums");
    let all = p.add_vca_track("All");
    p.assign_to_vca(snare, drums);
    p.assign_to_vca(snare, all);
    assert_eq!(
        p.vca_masters_of(snare).len(),
        2,
        "a track can sit in two VCAs"
    );
    p.assign_to_vca(drums, all);
    assert_eq!(
        p.vca_masters_of(drums),
        [all],
        "a VCA can be a member of another"
    );
    assert!(
        p.vca_controls_track(all, snare),
        "reachability walks upwards through the nesting"
    );
    assert!(!p.vca_controls_track(drums, all), "and is not symmetric");
}

#[test]
fn what_a_vca_refuses_and_why() {
    let mut p = Project::new();
    p.ensure_master_track();
    let master = p.master_track().unwrap();
    let gtr = p.add_track("Guitar", Uuid::nil());
    let a = p.add_vca_track("A");
    let b = p.add_vca_track("B");

    let why = p.can_assign_to_vca(a, a).unwrap_err();
    println!("self: {why}");
    assert!(
        p.can_assign_to_vca(master, a).is_err(),
        "the master bus cannot join a VCA"
    );
    p.assign_to_vca(master, a);
    assert!(
        p.vca_masters_of(master).is_empty(),
        "and the refusal is enforced"
    );
    assert!(
        p.can_assign_to_vca(a, gtr).is_err(),
        "an ordinary track is not a group to join"
    );

    p.assign_to_vca(a, b);
    let why = p.can_assign_to_vca(b, a).unwrap_err();
    assert_eq!(
        why,
        "\"A\" is already controlled by \"B\", so this would make a loop."
    );
    p.assign_to_vca(b, a);
    assert!(p.vca_masters_of(b).is_empty(), "the cycle is not created");
    let c = p.add_vca_track("C");
    p.assign_to_vca(b, c); // A <- B <- C
    assert!(
        p.can_assign_to_vca(c, a).is_err(),
        "a three-step loop is caught too"
    );

    // Folder relationships sum audio; a VCA has none to sum.
    p.set_track_parent(a, gtr);
    assert!(p.parent_of(a).is_nil(), "a VCA is not a folder child");
    p.set_track_parent(gtr, a);
    assert!(p.parent_of(gtr).is_nil(), "and a VCA is not a folder");
}

#[test]
fn vca_undo_and_round_trip() {
    let mut p = Project::new();
    let kick = p.add_track("Kick", Uuid::nil());
    let vca = p.add_vca_track("Drum VCA");
    p.assign_to_vca(kick, vca);
    p.undo();
    assert!(p.vca_masters_of(kick).is_empty(), "assignment is undoable");
    p.redo();
    assert_eq!(p.vca_masters_of(kick), [vca], "and redoable");

    let before = p.num_tracks();
    p.add_vca_track("Temp");
    assert_eq!(p.num_tracks(), before + 1);
    p.undo();
    assert_eq!(p.num_tracks(), before, "one undo removes all of a new VCA");

    let mut reopened = Project::new();
    assert!(reopened.load_graph_from_value(&p.graph().to_value()));
    assert!(reopened.caps(vca).unwrap().is_vca(), "the flag survives");
    assert_eq!(
        reopened.vca_masters_of(kick),
        [vca],
        "and so does the membership"
    );
}

#[test]
fn an_older_project_reads_exactly_as_it_did() {
    let mut p = Project::new();
    let t = p.add_track("One", Uuid::nil());
    let b = p.graph().get_box(t).unwrap();
    assert!(
        !b.has(key::IS_VCA) && !b.has(key::VCA_MASTERS),
        "neither key is written on an ordinary track"
    );
    assert!(p.vca_masters_of(t).is_empty() && p.caps(t).unwrap().carries_audio());
}

#[test]
fn coalescing_bakes_the_group_fader_into_its_members_in_float() {
    let mut p = Project::new();
    let a = p.add_track("A", Uuid::nil());
    let b = p.add_track("B", Uuid::nil());
    let vca = p.add_vca_track("V");
    assert!(p.can_coalesce_vca(vca).is_err(), "no members yet");
    p.assign_to_vca(a, vca);
    p.assign_to_vca(b, vca);
    assert_eq!(
        p.can_coalesce_vca(vca).unwrap_err(),
        "The group fader is already at unity - there is nothing to bake in."
    );
    p.set_track_gain(a, 0.3);
    p.set_track_gain(vca, 0.7);
    assert!((p.peak_gain_after_coalesce(vca) - 0.7).abs() < 1e-6);
    p.coalesce_vca(vca);
    let ga = p.graph().get_box(a).unwrap().get(key::GAIN).to_double();
    assert_eq!(
        ga,
        f64::from(0.3f32 * 0.7f32),
        "the product in FLOAT, as the runtime gains are: {ga}"
    );
    assert_eq!(p.track_gain(vca), 1.0, "the group fader is freed");
    p.undo();
    assert_eq!(p.track_gain(vca), 0.7, "and it is one undo step");
}

// --- track ops -------------------------------------------------------------------------------

#[test]
fn move_track_reorders_and_undoes() {
    let mut p = Project::new();
    let t0 = p.add_track("T0", Uuid::nil());
    p.add_track("T1", Uuid::nil());
    let t2 = p.add_track("T2", Uuid::nil());
    p.move_track(t2, 0);
    assert_eq!(p.tracks()[0], t2);
    assert_eq!(p.num_tracks(), 3);
    p.undo();
    assert_eq!(
        (p.tracks()[0], p.tracks()[2]),
        (t0, t2),
        "undo restores the order"
    );
}

#[test]
fn folders_are_derived_and_keep_their_subtree() {
    let mut p = Project::new();
    let f = p.add_track("Bus", Uuid::nil());
    let t = p.add_track("Lead", Uuid::nil());
    assert!(!p.is_folder(f), "a track with no children is not a folder");
    p.move_track_to(t, 1, f);
    assert_eq!(p.parent_of(t), f);
    assert!(
        p.is_folder(f),
        "a track becomes a folder once something is nested under it"
    );
    p.undo();
    assert!(
        p.parent_of(t).is_nil() && !p.is_folder(f),
        "undo un-nests it, one step"
    );
    p.move_track_to(t, 1, f);
    p.move_track_to(t, 1, Uuid::nil());
    assert!(p.parent_of(t).is_nil(), "moving to root clears the parent");

    let mut q = Project::new();
    let f = q.add_track("F", Uuid::nil());
    let a = q.add_track("A", Uuid::nil());
    q.add_track("B", Uuid::nil());
    q.move_track_to(a, 1, f);
    assert_eq!(
        names(&q),
        ["F", "A", "B"],
        "a nested child sits right after its folder"
    );
    q.move_track(f, 2);
    assert_eq!(
        names(&q),
        ["B", "F", "A"],
        "moving a folder carries its subtree"
    );
}

#[test]
fn deleting_tracks_keeps_children_and_is_one_step() {
    let mut p = Project::new();
    let f = p.add_track("F", Uuid::nil());
    let a = p.add_track("A", Uuid::nil());
    p.move_track_to(a, 1, f);
    p.remove_track(f);
    assert_eq!(names(&p), ["A"]);
    assert!(p.parent_of(a).is_nil(), "the freed child goes to top level");

    let mut q = Project::new();
    let a = q.add_track("A", Uuid::nil());
    q.add_track("B", Uuid::nil());
    let c = q.add_track("C", Uuid::nil());
    q.remove_tracks(&[a, c]);
    assert_eq!(names(&q), ["B"]);
    q.undo();
    assert_eq!(q.num_tracks(), 3, "one undo restores all of them");
    let two = [q.tracks()[0], q.tracks()[1]];
    q.set_tracks_colour(&two, 0xff33_4455);
    for t in two {
        assert_eq!(
            q.graph().get_box(t).unwrap().get(key::COLOUR).to_int() as u32,
            0xff33_4455
        );
    }
    q.undo();
    assert_eq!(
        q.graph().get_box(two[1]).unwrap().get(key::COLOUR).to_int(),
        0,
        "colouring all is one step"
    );

    let mut r = Project::new();
    r.ensure_master_track();
    let m = r.master_track().unwrap();
    r.remove_track(m);
    assert_eq!(r.master_track(), Some(m), "the master cannot be deleted");
}

#[test]
fn a_new_track_takes_no_input_until_told() {
    let mut p = Project::new();
    let t = p.add_track("New", Uuid::nil());
    assert_eq!(p.track_midi_source(t), NONE_SENTINEL);
    assert_eq!(p.track_input_bus(t), NONE_SENTINEL);
    p.graph_mut().set(t, key::INPUT_BUS, "");
    assert_eq!(
        p.track_input_bus(t),
        "",
        "an empty bus still means the default channels"
    );
}

#[test]
fn solo_rules() {
    let mut p = Project::new();
    p.ensure_master_track();
    let m = p.master_track().unwrap();
    let a = p.add_track("A", Uuid::nil());
    let b = p.add_track("B", Uuid::nil());
    p.set_track_soloed(m, true);
    assert!(
        !p.graph().get_box(m).unwrap().get(key::SOLOED).to_bool(),
        "the master cannot be soloed"
    );

    p.set_track_soloed(a, true);
    p.set_track_solo_exclusive(b);
    let soloed = |p: &Project, t| p.graph().get_box(t).unwrap().get(key::SOLOED).to_bool();
    assert!(
        !soloed(&p, a) && soloed(&p, b),
        "exclusive solo leaves only the target"
    );
    p.set_track_solo_exclusive(b);
    assert!(!soloed(&p, b), "and on the only soloed track it clears it");
    p.undo();
    assert!(soloed(&p, b), "each exclusive change is one undo step");
}

#[test]
fn names_are_trimmed_refused_when_empty_and_fixed_on_the_master() {
    let mut p = Project::new();
    p.ensure_master_track();
    let m = p.master_track().unwrap();
    let a = p.add_track("A", Uuid::nil());
    p.set_track_name(a, "  Lead  ");
    assert_eq!(p.track_name(a), "Lead");
    p.set_track_name(a, "   ");
    assert_eq!(p.track_name(a), "Lead", "an empty name is refused");
    p.set_track_name(m, "Main");
    assert_eq!(p.track_name(m), "Master");
    assert_eq!(p.unique_track_name("Lead"), "Lead 2");
}

/// Undoing the first switch of a track's feed to its parent turns it back ON (absent is on); the
/// undo leaves the key holding Void, which reads as absent (lane J's report).
#[test]
fn undoing_the_first_feed_switch_turns_the_feed_back_on() {
    let mut p = Project::new();
    let t = p.add_track("T", Uuid::nil());
    assert!(p.master_send(t), "absent is on");
    p.set_master_send(t, false);
    assert!(!p.master_send(t));
    p.undo();
    assert!(p.master_send(t), "the undo turns it back on");
}

/// C++ `anyTrackWantsInput`: an armed or a monitoring track wants an input; nothing else does.
#[test]
fn a_track_wants_input_while_it_is_armed_or_monitoring() {
    let mut p = Project::new();
    let a = p.add_track("A", Uuid::nil());
    let b = p.add_track("B", Uuid::nil());
    assert!(!p.any_track_wants_input(), "a new project opens no input");
    p.set_track_armed(a, true);
    assert!(p.any_track_wants_input(), "armed");
    p.set_track_armed(a, false);
    p.set_track_monitoring(b, true);
    assert!(p.any_track_wants_input(), "monitoring");
    p.set_track_monitoring(b, false);
    assert!(!p.any_track_wants_input(), "neither");
}
