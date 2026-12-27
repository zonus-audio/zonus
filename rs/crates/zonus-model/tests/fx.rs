//! FX chains, graph side: the pure tree surgery of `engine/FxTree` and the box edits of
//! `ProjectFx.cpp` -- the `[fx trees]` block of `Tests_FxBoxBacked` and `Tests_FxTreeEdits`, through
//! hosted-plugin boxes (a native device's parameters need the device).

use zonus_box::{Uuid, Value};
use zonus_model::fx_tree::{self, Kind, Node};
use zonus_model::plugin::{DeviceState, PluginRef};
use zonus_model::project::{FxPlacement, PathPoint, Project};
use zonus_model::schema::{self, key};

fn dev(i: i32) -> Node {
    Node::device(i)
}

fn ser(c: Vec<Node>) -> Node {
    Node {
        kind: Kind::Serial,
        device: -1,
        children: c,
    }
}

fn par(c: Vec<Node>) -> Node {
    Node {
        kind: Kind::Parallel,
        device: -1,
        children: c,
    }
}

#[test]
fn normalise_splices_drops_and_collapses() {
    let mut t = ser(vec![
        ser(vec![dev(0), dev(1)]),
        par(vec![]),
        par(vec![dev(2)]),
        par(vec![par(vec![dev(3), dev(4)]), dev(5)]),
    ]);
    fx_tree::normalize(&mut t, true);
    assert_eq!(
        t,
        ser(vec![
            dev(0),
            dev(1),
            dev(2),
            par(vec![dev(3), dev(4), dev(5)])
        ])
    );
}

#[test]
fn the_moves() {
    let base = || ser(vec![dev(0), dev(1), dev(2)]);
    let mut t = base();
    fx_tree::move_parallel(&mut t, 2, 0);
    assert_eq!(t, ser(vec![par(vec![dev(0), dev(2)]), dev(1)]));
    fx_tree::move_serial_after(&mut t, 1, 0);
    assert_eq!(t, ser(vec![par(vec![ser(vec![dev(0), dev(1)]), dev(2)])]));
    fx_tree::place_at_branch_end(&mut t, 3, 2);
    assert_eq!(
        t,
        ser(vec![par(vec![
            ser(vec![dev(0), dev(1)]),
            ser(vec![dev(2), dev(3)])
        ])])
    );
    // Before a device inside a branch: that branch grows, the split stays.
    let mut branch = t.clone();
    fx_tree::move_serial_before(&mut branch, 3, 0);
    assert_eq!(
        branch,
        ser(vec![par(vec![ser(vec![dev(3), dev(0), dev(1)]), dev(2)])])
    );
    fx_tree::move_stage_after(&mut t, 1, 2);
    assert_eq!(
        t,
        ser(vec![par(vec![dev(0), ser(vec![dev(2), dev(3)])]), dev(1)])
    );
    fx_tree::move_stage_before(&mut t, 3, 1);
    assert_eq!(t, ser(vec![par(vec![dev(0), dev(2)]), dev(3), dev(1)]));

    let mut t = base();
    fx_tree::place_at_branch_end(&mut t, 0, 2);
    assert_eq!(
        t,
        ser(vec![dev(1), dev(2), dev(0)]),
        "no parallel ancestor: a new top-level slot"
    );
    let mut t = base();
    fx_tree::move_serial_after(&mut t, 1, 1);
    assert_eq!(t, base(), "onto itself: nothing");

    let mut t = base();
    assert!(fx_tree::detach_device(&mut t, 1));
    fx_tree::reindex_after_removal(&mut t, 1);
    assert_eq!(t, ser(vec![dev(0), dev(1)]));
    let mut t = ser(vec![dev(0), dev(-1), par(vec![dev(7), dev(1)])]);
    fx_tree::drop_unknown_devices(&mut t, 2);
    assert_eq!(t, ser(vec![dev(0), dev(1)]));
}

#[test]
fn the_box_form_maps_ids_both_ways() {
    let ids: Vec<Uuid> = (0..3).map(|_| Uuid::new_v4()).collect();
    let t = ser(vec![par(vec![dev(0), dev(2)]), dev(1), dev(9)]);
    let v = fx_tree::index_tree_to_value(&t, &ids);
    let leaf = &v.get("c").as_array().unwrap()[1];
    assert!(
        leaf.get("k").to_int() == 0 && leaf.get("d").to_text() == zonus_box::uuid_to_string(ids[1])
    );
    assert_eq!(
        v.get("c").as_array().unwrap()[2].get("d").to_text(),
        "",
        "an unknown index writes no id"
    );
    let back = fx_tree::value_to_index_tree(&v, &ids);
    assert_eq!(back, ser(vec![par(vec![dev(0), dev(2)]), dev(1), dev(-1)]));
    assert_eq!(
        fx_tree::value_to_index_tree(&Value::Void, &ids),
        ser(vec![]),
        "absent reads as an empty serial"
    );
}

fn devices_in(p: &Project, tree: Uuid) -> Vec<Uuid> {
    p.graph()
        .get_box(tree)
        .map(|b| schema::child_ids(b, key::FX))
        .unwrap_or_default()
}

#[test]
fn fx_trees() {
    let mut p = Project::new();
    let t = p.add_track("T", Uuid::nil());
    let trees = p.fx_tree_ids(t);
    assert_eq!(trees.len(), 1, "a fresh track has one tree");
    let def = trees[0];
    assert!(p.fx_tree_tap(def) == PathPoint::PrePan && p.fx_tree_return(def) == PathPoint::PrePan);
    assert!(p.is_fx_tree_enabled(def) && p.fx_tree_wet(def) == 1.0);
    let d = p.add_plugin_effect(t, &PluginRef::new("vst3", "x", "X"));
    assert!(
        !d.is_nil() && p.effect_ids(t) == [d],
        "into the default tree"
    );

    assert!(Project::is_legal_anchor_pair(
        PathPoint::PrePan,
        PathPoint::PostFader
    ));
    assert!(Project::is_legal_anchor_pair(
        PathPoint::PostPan,
        PathPoint::PostPan
    ));
    assert!(!Project::is_legal_anchor_pair(
        PathPoint::PostFader,
        PathPoint::PrePan
    ));
    assert!(
        p.add_fx_tree(t, PathPoint::PostFader, PathPoint::PrePan, 1.0)
            .is_nil()
            && p.fx_tree_ids(t).len() == 1
    );

    let second = p.add_fx_tree(t, PathPoint::PostPan, PathPoint::PostFader, 0.5);
    assert!(!second.is_nil() && p.fx_tree_ids(t).len() == 2);
    assert!(
        p.fx_tree_tap(second) == PathPoint::PostPan
            && p.fx_tree_return(second) == PathPoint::PostFader
            && p.fx_tree_wet(second) == 0.5
    );
    p.set_fx_tree_anchors(second, PathPoint::PostFader, PathPoint::PostPan);
    assert_eq!(
        p.fx_tree_return(second),
        PathPoint::PostFader,
        "a feedback pair is refused"
    );
    p.set_fx_tree_enabled(second, false);
    p.set_fx_tree_wet(second, 7.0);
    assert!(
        !p.is_fx_tree_enabled(second) && p.is_fx_tree_enabled(def) && p.fx_tree_wet(second) == 1.0
    );

    p.remove_fx_tree(t, def);
    assert_eq!(p.fx_tree_ids(t).len(), 2, "the default tree stays");
    let in_second = p.add_plugin_effect_at(
        t,
        &PluginRef::new("vst3", "y", "Y"),
        Uuid::nil(),
        FxPlacement::SerialAfter,
        second,
    );
    p.remove_fx_tree(t, second);
    assert!(p.fx_tree_ids(t).len() == 1 && p.effect_ids(t) == [d]);
    assert!(!p.graph().contains(in_second), "its devices went with it");
    p.undo();
    assert!(p.fx_tree_ids(t).len() == 2 && p.graph().contains(in_second));
}

#[test]
fn a_device_is_edited_in_the_tree_that_holds_it() {
    let mut p = Project::new();
    let t = p.add_track("Guitar", Uuid::nil());
    let other = p.add_track("Other", Uuid::nil());
    let second = p.add_fx_tree(t, PathPoint::PostPan, PathPoint::PostPan, 1.0);
    let others = p.add_fx_tree(other, PathPoint::PostPan, PathPoint::PostPan, 1.0);
    let def = p.fx_tree_ids(t)[0];
    let add = |p: &mut Project, anchor, tree| {
        p.add_plugin_effect_at(
            t,
            &PluginRef::new("vst3", "x", "X"),
            anchor,
            FxPlacement::SerialAfter,
            tree,
        )
    };

    let a = add(&mut p, Uuid::nil(), second);
    assert!(devices_in(&p, second) == [a] && devices_in(&p, def).is_empty());
    let b = add(&mut p, a, Uuid::nil());
    let c = add(&mut p, a, def);
    assert!(
        devices_in(&p, second) == [a, b, c] && devices_in(&p, def).is_empty(),
        "beside a device: its tree"
    );
    let d = add(&mut p, Uuid::nil(), others);
    assert!(
        devices_in(&p, def) == [d] && devices_in(&p, others).is_empty(),
        "another track's tree is ignored"
    );

    // b and c each went in straight after a: [a, c, b]. b beside a in parallel wraps a.
    p.move_effect_parallel(t, b, a);
    let layout = fx_tree::value_to_index_tree(
        &p.graph().get_box(second).unwrap().get(key::FX_TREE),
        &devices_in(&p, second),
    );
    assert_eq!(
        layout,
        ser(vec![par(vec![dev(0), dev(1)]), dev(2)]),
        "{layout:?}"
    );
    let mark = p.graph().history_mark();
    p.move_effect_serial_after(t, a, d);
    assert_eq!(
        p.graph().history_mark(),
        mark,
        "across trees: nothing, no step"
    );

    p.remove_effect(t, c);
    assert!(
        devices_in(&p, second) == [a, b] && devices_in(&p, def) == [d] && !p.graph().contains(c)
    );
    p.undo();
    assert!(devices_in(&p, second).contains(&c));
}

#[test]
fn device_flags_params_and_channels() {
    let mut p = Project::new();
    let t = p.add_track("T", Uuid::nil());
    let d = p.add_plugin_effect(t, &PluginRef::new("clap", "z", "Z"));
    let get = |p: &Project, k: &str| p.graph().get_box(d).unwrap().get(k);
    assert!(
        PluginRef::of(p.graph().get_box(d).unwrap()) == Some(PluginRef::new("clap", "z", "Z"))
            && get(&p, key::DEVICE_ID).is_void()
    );

    p.set_effect_mix(d, 1.5);
    p.set_effect_bypassed(d, true);
    p.set_effect_muted(d, true);
    p.set_effect_soloed(d, true);
    p.set_effect_dry_muted(d, true);
    assert!(
        get(&p, key::MIX).to_double() == 1.0
            && get(&p, key::BYPASS).to_bool()
            && get(&p, key::DRY_MUTE).to_bool()
    );
    assert_eq!(
        get(&p, &schema::param_key("drymute")).to_double(),
        1.0,
        "the device's own switch, unconditionally"
    );
    p.undo();
    assert!(
        !get(&p, key::DRY_MUTE).to_bool() && get(&p, &schema::param_key("drymute")).is_void(),
        "one step"
    );

    p.set_effect_param(d, "cutoff", 0.3);
    assert_eq!(
        get(&p, &schema::param_key("cutoff")).to_double(),
        f64::from(0.3_f32)
    );
    let mark = p.graph().history_mark();
    p.seed_effect_param(d, "q", 0.7);
    p.seed_effect_param(d, "cutoff", 0.9);
    assert!(
        p.graph().history_mark() == mark
            && get(&p, &schema::param_key("cutoff")).to_double() == f64::from(0.3_f32),
        "seeding is view state, and never over a value"
    );
    p.apply_device_preset(
        d,
        "Warm",
        &[("a".into(), 1.0), ("b".into(), 2.0)].into_iter().collect(),
    );
    assert!(
        get(&p, key::PRESET_NAME).to_text() == "Warm"
            && get(&p, &schema::param_key("b")).to_double() == 2.0
    );
    p.undo();
    assert!(
        get(&p, key::PRESET_NAME).is_void() && get(&p, &schema::param_key("a")).is_void(),
        "one step"
    );

    assert_eq!(p.effect_channel_offset(d), 0);
    p.set_effect_channel_count(d, 0);
    assert!(
        get(&p, key::CHANNEL_COUNT).is_void(),
        "absent stays absent at the default"
    );
    p.set_effect_window(d, -3, -9);
    assert!(
        p.effect_channel_offset(d) == 0
            && p.effect_channel_count(d) == -1
            && get(&p, key::CHANNEL_OFFSET).to_int() == 0
    );
    p.undo();
    assert!(
        get(&p, key::CHANNEL_COUNT).is_void(),
        "the window is one step"
    );

    let src = p.add_track("Kick", Uuid::nil());
    assert_eq!(p.device_sidechain_tap(d, 0), 1, "absent is pre-fader");
    p.set_device_sidechain_source(d, 1, src, 9);
    assert!(p.device_sidechain_source(d, 1) == src && p.device_sidechain_tap(d, 1) == 2);
    assert_eq!(p.track_of_device(d), Some(t));

    p.set_effect_mixer_preview(d, 120, true);
    assert_eq!(p.effect_mixer_preview(d), (true, 120, true));
    p.clear_effect_mixer_preview(d);
    assert_eq!(p.effect_mixer_preview(d), (false, 0, false));
}

#[test]
fn a_frozen_track_locks_its_devices_and_trees() {
    let mut p = Project::new();
    let t = p.add_track("T", Uuid::nil());
    let second = p.add_fx_tree(t, PathPoint::PostPan, PathPoint::PostPan, 1.0);
    let d = p.add_plugin_effect_at(
        t,
        &PluginRef::new("vst3", "x", "X"),
        Uuid::nil(),
        FxPlacement::SerialAfter,
        second,
    );
    p.set_track_frozen(t, true);
    p.note_frozen_audio(t, true);
    assert!(p.is_device_edit_locked(d) && p.is_fx_tree_edit_locked(second));
    p.set_effect_mix(d, 0.2);
    p.set_fx_tree_wet(second, 0.2);
    assert!(
        p.add_plugin_effect(t, &PluginRef::new("vst3", "y", "Y"))
            .is_nil()
    );
    assert_eq!(p.graph().get_box(d).unwrap().get(key::MIX).to_double(), 1.0);
    p.note_frozen_audio(t, false);
    assert!(!p.is_device_edit_locked(d), "no freeze audio, no lock");
}

#[test]
fn a_vca_takes_no_inserts() {
    let mut p = Project::new();
    let v = p.add_vca_track("V");
    assert!(
        p.add_plugin_effect(v, &PluginRef::new("vst3", "x", "X"))
            .is_nil()
    );
    assert!(
        p.add_plugin_effect(Uuid::nil(), &PluginRef::new("vst3", "x", "X"))
            .is_nil()
    );
    let t = p.add_track("T", Uuid::nil());
    assert!(
        p.add_plugin_effect(t, &PluginRef::new("clap", "", "Nameless"))
            .is_nil()
    );
}

fn state_of(plugin: &str) -> DeviceState {
    DeviceState::of_data(format!("state of {plugin}"))
}

#[derive(Debug)]
struct FakeRuntime;

impl zonus_model::project::DeviceRuntime for FakeRuntime {
    fn whole_state(&self, _: &zonus_box::BoxData) -> Option<zonus_model::project::RunningState> {
        None
    }

    fn running_state(
        &self,
        device: &zonus_box::BoxData,
    ) -> Option<zonus_model::project::RunningState> {
        PluginRef::of(device).map(|plugin| zonus_model::project::RunningState {
            state: state_of(&plugin.key()),
            stand_in: plugin.format == "missing",
        })
    }
}

#[test]
fn the_runtime_state_goes_onto_the_box_before_a_device_goes() {
    let mut p = Project::new();
    p.set_device_runtime(Some(Box::new(FakeRuntime)));
    let t = p.add_track("T", Uuid::nil());
    let missing = p.add_plugin_effect(t, &PluginRef::new("missing", "gone", "Gone"));
    p.remove_effect(t, missing);
    p.undo();
    assert_eq!(
        DeviceState::of(p.graph().get_box(missing).unwrap()),
        Some(state_of("missing:gone")),
        "removal writes even a stand-in's"
    );

    let mut q = Project::new();
    q.set_device_runtime(Some(Box::new(FakeRuntime)));
    let t = q.add_track("T", Uuid::nil());
    let live = q.add_plugin_effect(t, &PluginRef::new("vst3", "live", "Live"));
    let missing = q.add_plugin_effect(t, &PluginRef::new("missing", "gone", "Gone"));
    q.remove_track(t);
    q.undo();
    assert_eq!(
        DeviceState::of(q.graph().get_box(live).unwrap()),
        Some(state_of("vst3:live"))
    );
    assert!(
        q.graph()
            .get_box(missing)
            .unwrap()
            .get(key::PLUGIN_STATE)
            .is_void(),
        "the bulk snapshot skips stand-ins"
    );
}
