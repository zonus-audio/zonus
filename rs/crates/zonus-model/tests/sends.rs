//! Sends, hardware sends and the bus layout: `Tests_SendRoute`, `Tests_CueMix`, and the model half
//! of `Tests_Routing`'s send blocks (the render half waits for the engine).

use zonus_box::{Uuid, Value};
use zonus_model::bus_layout::LogicalBus;
use zonus_model::cue;
use zonus_model::project::{Project, SendChannels};
use zonus_model::schema::key;
use zonus_model::sendroute::{self, Verdict};

const DEFAULT: SendChannels = SendChannels {
    src_first: 0,
    src_count: 0,
    dst_first: 0,
};

fn tap_into(p: &Project, src: Uuid, bus: Uuid) -> i32 {
    let i = cue::send_index_into(p, src, bus);
    if i < 0 {
        -1
    } else {
        p.sends(src)[i as usize].tap
    }
}

#[test]
fn the_verdicts_have_reasons() {
    let mut p = Project::new();
    let vox = p.add_track("Vox", Uuid::nil());
    let reverb = p.add_track("Reverb", Uuid::nil());
    let delay = p.add_track("Delay", Uuid::nil());
    let vca = p.add_vca_track("VCA 1");
    p.ensure_master_track();
    let master = p.master_track().expect("a master");

    let cases = [
        (vox, reverb, Verdict::Ok),
        (vox, vox, Verdict::Itself),
        (vox, master, Verdict::Master),
        (master, reverb, Verdict::Master),
        (vox, vca, Verdict::Vca),
        (vca, reverb, Verdict::Vca),
        (vox, Uuid::nil(), Verdict::Missing),
    ];
    for (a, b, want) in cases {
        assert_eq!(
            sendroute::check(&p, a, b),
            want,
            "{} -> {}",
            p.track_name(a),
            p.track_name(b)
        );
    }

    p.add_send(vox, reverb, 1.0, false, 0.0, DEFAULT);
    assert_eq!(sendroute::check(&p, vox, reverb), Verdict::Duplicate);
    p.add_send(
        vox,
        delay,
        1.0,
        false,
        0.0,
        SendChannels {
            src_first: 2,
            src_count: 2,
            dst_first: 0,
        },
    );
    assert_eq!(
        sendroute::check(&p, vox, delay),
        Verdict::Ok,
        "a channel-mapped send leaves room"
    );

    p.add_send(delay, reverb, 1.0, false, 0.0, DEFAULT);
    assert_eq!(sendroute::check(&p, reverb, delay), Verdict::Feedback);
    assert_eq!(
        sendroute::check(&p, reverb, vox),
        Verdict::Feedback,
        "through a chain"
    );

    // The verdict agrees with add_send on everything add_send decides.
    let all = [vox, reverb, delay, vca, master];
    for a in all {
        for b in all {
            let v = sendroute::check(&p, a, b);
            let idx = p.add_send(a, b, 1.0, false, 0.0, DEFAULT);
            if idx >= 0 {
                p.undo();
            }
            assert_eq!(
                idx >= 0,
                matches!(v, Verdict::Ok | Verdict::Feedback),
                "{} -> {}: {v:?}",
                p.track_name(a),
                p.track_name(b)
            );
        }
    }

    assert!(
        !sendroute::worth_listing(Verdict::Itself)
            && !sendroute::worth_listing(Verdict::Master)
            && !sendroute::worth_listing(Verdict::Vca)
    );
    assert!(
        sendroute::worth_listing(Verdict::Duplicate)
            && sendroute::worth_listing(Verdict::Feedback)
            && sendroute::worth_listing(Verdict::Ok)
    );
    assert_eq!(sendroute::reason(Verdict::Ok), "");
    assert_eq!(sendroute::reason(Verdict::Feedback), "would feed back");
}

#[test]
fn add_if_allowed_makes_the_default_send() {
    let mut p = Project::new();
    let a = p.add_track("A", Uuid::nil());
    let b = p.add_track("B", Uuid::nil());
    assert_eq!(sendroute::add_if_allowed(&mut p, a, b, false), 0);
    let s = &p.sends(a)[0];
    assert!(
        (s.gain - 1.0).abs() < 1.0e-6 && s.tap == 0,
        "0 dB, post-fader"
    );
    assert_eq!(
        sendroute::add_if_allowed(&mut p, a, b, false),
        -1,
        "again: nothing"
    );
    assert!(
        sendroute::add_if_allowed(&mut p, b, a, false) == -1 && p.sends(b).is_empty(),
        "a loop"
    );
    let c = p.add_track("C", Uuid::nil());
    let pre = sendroute::add_if_allowed(&mut p, a, c, true);
    assert!(
        pre >= 0 && p.sends(a)[pre as usize].tap == 1,
        "pre-fader when asked"
    );
}

#[test]
fn a_cable_is_judged_against_the_project_before_the_drop() {
    // C++ judged every pair against runtime tracks reconciled on COMMIT; so does this. Pairs that
    // close a loop with each other are both made, one undo step.
    let mut p = Project::new();
    let a = p.add_track("A", Uuid::nil());
    let b = p.add_track("B", Uuid::nil());
    assert_eq!(
        sendroute::add_all_if_allowed(&mut p, &[(a, b), (b, a), (a, b), (a, a)], false),
        2
    );
    assert!(p.sends(a).len() == 1 && p.sends(b).len() == 1);
    p.undo();
    assert!(p.sends(a).is_empty() && p.sends(b).is_empty(), "one step");
}

#[test]
fn send_edits_write_fresh_objects_in_one_step_each() {
    let mut p = Project::new();
    let a = p.add_track("A", Uuid::nil());
    let b = p.add_track("B", Uuid::nil());
    assert_eq!(p.add_send(a, b, 0.3, false, -0.2, DEFAULT), 0);
    let s = &p.sends(a)[0];
    assert!(
        s.gain == 0.3_f32 && s.pan == -0.2_f32 && s.target == b,
        "{s:?}"
    );
    // Stored as the float widened, exactly as C++ writes `(double) gain`.
    let stored = p.graph().get_box(a).unwrap().get(key::SENDS);
    assert_eq!(
        stored.as_array().unwrap()[0].get("gain").to_double(),
        f64::from(0.3_f32)
    );
    assert!(
        stored.as_array().unwrap()[0].get("srcChannel").is_void(),
        "default channels are absent"
    );

    p.set_send_gain(a, 0, 0.5);
    p.set_send_pan(a, 0, 0.25);
    p.set_send_tap(a, 0, 2);
    p.set_send_mute(a, 0, true);
    p.set_send_phase(a, 0, true);
    p.set_send_channels(
        a,
        0,
        SendChannels {
            src_first: -1,
            src_count: 1,
            dst_first: 3,
        },
    );
    let s = &p.sends(a)[0];
    assert!(
        s.gain == 0.5 && s.pan == 0.25 && s.tap == 2 && s.mute && s.phase,
        "{s:?}"
    );
    assert!(s.src_first == 0 && s.src_count == 1 && s.dst_first == 3);
    p.undo();
    let s = &p.sends(a)[0];
    assert!(
        s.src_count == 0 && s.dst_first == 0 && s.phase,
        "the channels were one step"
    );
    p.set_send_gain(a, 7, 0.1);
    p.remove_send(a, 0);
    assert!(p.sends(a).is_empty());
    assert_eq!(
        p.add_send(a, a, 1.0, false, 0.0, DEFAULT),
        -1,
        "no self send"
    );
}

#[test]
fn hardware_sends() {
    let mut p = Project::new();
    let t = p.add_track("T", Uuid::nil());
    let vca = p.add_vca_track("V");
    p.ensure_master_track();
    let master = p.master_track().unwrap();
    let hw = |p: &Project, t| {
        p.graph()
            .get_box(t)
            .unwrap()
            .get(key::HW_SENDS)
            .as_array()
            .map_or(0, <[Value]>::len)
    };
    assert_eq!(p.add_hw_send(t, "Cue", 1.0, false, 0.0, DEFAULT), 0);
    assert_eq!(
        p.add_hw_send(t, "Cue", 1.0, false, 0.0, DEFAULT),
        -1,
        "duplicate"
    );
    assert_eq!(
        p.add_hw_send(
            t,
            "Cue",
            1.0,
            true,
            0.0,
            SendChannels {
                src_first: 0,
                src_count: 1,
                dst_first: 1
            }
        ),
        1
    );
    assert_eq!(p.add_hw_send(t, "", 1.0, false, 0.0, DEFAULT), -1);
    assert_eq!(
        p.add_hw_send(master, "Cue", 1.0, false, 0.0, DEFAULT),
        -1,
        "the master is the output"
    );
    assert_eq!(p.add_hw_send(vca, "Cue", 1.0, false, 0.0, DEFAULT), -1);
    p.set_hw_send_gain(t, 1, 0.5);
    p.set_hw_send_tap(t, 1, 2);
    let o = p
        .graph()
        .get_box(t)
        .unwrap()
        .get(key::HW_SENDS)
        .as_array()
        .unwrap()[1]
        .clone();
    assert!(
        o.get("bus").to_text() == "Cue"
            && o.get("gain").to_double() == 0.5
            && o.get("tap").to_int() == 2
    );
    p.remove_hw_send(t, 0);
    assert_eq!(hw(&p, t), 1);
}

#[test]
fn feeds_into_a_bus() {
    let mut p = Project::new();
    let gtr = p.add_track("Guitar Live", Uuid::nil());
    let drm = p.add_track("Drums Live", Uuid::nil());
    let iem = p.add_track("IEM A", Uuid::nil());
    let fx = p.add_track("Reverb", Uuid::nil());
    assert!(cue::send_index_into(&p, gtr, iem) == -1 && !cue::has_receives(&p, iem));
    p.add_send(gtr, fx, 1.0, false, 0.0, DEFAULT);
    p.add_send(gtr, iem, 0.5, false, 0.0, DEFAULT);
    assert!(cue::send_index_into(&p, gtr, iem) == 1 && cue::send_index_into(&p, gtr, fx) == 0);
    assert!(cue::has_receives(&p, iem) && cue::send_index_into(&p, drm, iem) == -1);
    p.remove_send(gtr, 1);
    assert!(!cue::has_receives(&p, iem) && cue::send_index_into(&p, gtr, fx) == 0);
    assert_eq!(cue::send_index_into(&p, gtr, Uuid::nil()), -1);
}

#[test]
fn convert_a_bus_to_one_tap_in_one_step() {
    let mut p = Project::new();
    let [gtr, drm, bck, iem, fx] =
        ["Guitar", "Drums", "Backing", "IEM A", "Reverb"].map(|n| p.add_track(n, Uuid::nil()));
    p.add_send(gtr, iem, 1.0, false, 0.0, DEFAULT);
    p.add_send(drm, iem, 1.0, false, 0.0, DEFAULT);
    p.add_send(bck, iem, 1.0, true, 0.0, DEFAULT);
    p.add_send(gtr, fx, 1.0, false, 0.0, DEFAULT);
    assert_eq!(cue::feeds_into(&p, iem).len(), 3);
    assert_eq!(p.set_send_taps_into(iem, 1), 2);
    assert_eq!(
        [
            tap_into(&p, gtr, iem),
            tap_into(&p, drm, iem),
            tap_into(&p, bck, iem),
            tap_into(&p, gtr, fx)
        ],
        [1, 1, 1, 0]
    );
    p.undo();
    assert_eq!(
        [
            tap_into(&p, gtr, iem),
            tap_into(&p, drm, iem),
            tap_into(&p, bck, iem)
        ],
        [0, 0, 1],
        "one step"
    );
    assert_eq!(p.set_send_taps_into(iem, 0), 1);
    assert_eq!(p.set_send_taps_into(iem, 0), 0, "nothing left to move");
}

#[test]
fn copy_the_main_mix_into_a_bus() {
    let mut p = Project::new();
    let gtr = p.add_track("Guitar Live", Uuid::nil());
    let drm = p.add_track("Drums Live", Uuid::nil());
    let iem = p.add_track("IEM A", Uuid::nil());
    let vca = p.add_vca_track("V");
    p.set_track_gain(gtr, 0.5);
    p.set_track_pan(gtr, -0.75);
    p.set_track_gain(drm, 0.25);
    p.set_track_pan(drm, 0.5);
    p.add_send(drm, iem, 1.0, false, 0.0, DEFAULT);
    assert_eq!(p.copy_main_mix_into_sends(iem), 2);
    let gs = p.sends(gtr)[cue::send_index_into(&p, gtr, iem) as usize].clone();
    let ds = p.sends(drm)[cue::send_index_into(&p, drm, iem) as usize].clone();
    assert!(
        gs.gain == 0.5 && gs.pan == -0.75 && gs.tap == 1,
        "created pre-fader: {gs:?}"
    );
    assert!(
        ds.gain == 0.25 && ds.pan == 0.5 && ds.tap == 0,
        "overwritten, its tap kept: {ds:?}"
    );
    assert!(cue::send_index_into(&p, vca, iem) == -1 && cue::send_index_into(&p, iem, iem) == -1);
    p.undo();
    assert_eq!(cue::send_index_into(&p, gtr, iem), -1, "one step");
    assert_eq!(p.sends(drm)[0].gain, 1.0);
}

#[test]
fn the_main_mix_is_its_top_level_terms() {
    let mut p = Project::new();
    let drums = p.add_track("Drums", Uuid::nil());
    let kick = p.add_track("Kick", drums);
    let snare = p.add_track("Snare", drums);
    let bass = p.add_track("Bass", Uuid::nil());
    let fx_only = p.add_track("Reverb return", Uuid::nil());
    let iem = p.add_track("IEM A", Uuid::nil());
    p.set_master_send(fx_only, false);
    assert!(p.feeds_main_mix_directly(drums) && !p.feeds_main_mix_directly(kick));
    assert!(p.feeds_main_mix_directly(bass) && !p.feeds_main_mix_directly(fx_only));
    assert_eq!(p.copy_main_mix_into_sends(iem), 2);
    assert!(cue::send_index_into(&p, drums, iem) >= 0 && cue::send_index_into(&p, bass, iem) >= 0);
    assert!(
        cue::send_index_into(&p, kick, iem) == -1 && cue::send_index_into(&p, snare, iem) == -1
    );
    assert_eq!(cue::send_index_into(&p, fx_only, iem), -1);
}

#[test]
fn feedback_walks_terminate() {
    let mut p = Project::new();
    let [a, b, iem, far] = ["A", "B", "IEM A", "Unrelated"].map(|n| p.add_track(n, Uuid::nil()));
    assert!(cue::would_feed_back(&p, iem, iem) && !cue::would_feed_back(&p, a, iem));
    p.add_send(iem, a, 1.0, false, 0.0, DEFAULT);
    p.add_send(a, b, 1.0, false, 0.0, DEFAULT);
    assert!(cue::would_feed_back(&p, a, iem) && cue::would_feed_back(&p, b, iem));
    assert!(!cue::would_feed_back(&p, far, iem));
    p.add_send(b, iem, 1.0, false, 0.0, DEFAULT);
    assert!(cue::would_feed_back(&p, b, iem), "terminates on a cycle");
}

#[test]
fn the_runtime_list_skips_sends_without_a_target_and_reads_legacy_pre() {
    let mut p = Project::new();
    let a = p.add_track("A", Uuid::nil());
    let b = p.add_track("B", Uuid::nil());
    let legacy: Value = vec![
        Value::from(
            zonus_box::Object::new()
                .with("target", "")
                .with("gain", 1.0),
        ),
        Value::from(
            zonus_box::Object::new()
                .with("target", zonus_box::uuid_to_string(b).as_str())
                .with("gain", 0.5)
                .with("pre", true),
        ),
    ]
    .into_iter()
    .collect();
    p.graph_mut().set(a, key::SENDS, legacy);
    let s = p.sends(a);
    assert!(s.len() == 1 && s[0].tap == 1 && s[0].gain == 0.5, "{s:?}");
    assert_eq!(
        cue::send_index_into(&p, a, b),
        0,
        "a runtime index, as C++'s"
    );
}

#[test]
fn bus_layouts_are_view_state() {
    let mut p = Project::new();
    assert!(p.input_bus_layout().is_empty());
    let mark = p.graph().history_mark();
    p.set_input_bus_layout(&[
        LogicalBus {
            name: "Mic".into(),
            width: 1,
        },
        LogicalBus {
            name: "".into(),
            width: 2,
        },
    ]);
    p.set_output_bus_layout(&[
        LogicalBus {
            name: "Main".into(),
            width: 0,
        },
        LogicalBus {
            name: "Surround".into(),
            width: 6,
        },
    ]);
    assert_eq!(p.graph().history_mark(), mark, "no undo step");
    assert_eq!(
        p.input_bus_layout(),
        [LogicalBus {
            name: "Mic".into(),
            width: 1
        }],
        "nameless busses dropped on read"
    );
    assert_eq!(
        p.output_bus_layout(),
        [
            LogicalBus {
                name: "Main".into(),
                width: 1
            },
            LogicalBus {
                name: "Surround".into(),
                width: 6
            }
        ]
    );
    let root = p.root();
    let stored = p.graph().get_box(root).unwrap().get(key::OUTPUT_BUS_LAYOUT);
    assert!(
        stored.as_array().unwrap()[1].get("stereo").to_bool(),
        "stereo rides beside width"
    );
    // A project from before widths said only mono or stereo.
    let old: Value = vec![Value::from(
        zonus_box::Object::new()
            .with("name", "Old")
            .with("stereo", true),
    )]
    .into_iter()
    .collect();
    p.graph_mut().set(root, key::INPUT_BUS_LAYOUT, old);
    assert_eq!(
        p.input_bus_layout(),
        [LogicalBus {
            name: "Old".into(),
            width: 2
        }]
    );
}

/// What the routing matrix reads off a track (C++ `Track::getNumChannels`, `getHwSends`,
/// `getParentSourceChannel` / `getParentChannelCount` / `getParentFirstChannel`, `getMasterSend`),
/// from the boxes, as the runtime is built from them.
#[test]
fn the_routing_matrix_reads_a_tracks_width_hardware_sends_and_parent_mapping() {
    use zonus_model::project::{ParentMapping, TrackHwSend};
    let mut p = Project::new();
    p.ensure_master_track();
    let folder = p.add_track("Folder", Uuid::nil());
    let child = p.add_track("Child", folder);
    assert_eq!(p.track_channels(child), 2, "absent is two");
    p.set_track_channels(child, 6);
    assert_eq!(p.track_channels(child), 6);

    assert_eq!(
        p.track_parent_mapping(child),
        ParentMapping::default(),
        "a track that never had a mapping: 0/0/0"
    );
    // C++ Tests_RoutingMatrix: the feed off, then a group chosen with the feed asked back on.
    p.set_master_send(child, false);
    p.set_track_parent_mapping(child, 4, 2, 0, true);
    assert_eq!(
        (p.track_parent_mapping(child), p.master_send(child)),
        (
            ParentMapping {
                src_first: 4,
                count: 2,
                dst_first: 0
            },
            true
        ),
        "the reader says 4/2/0 and the feed is on"
    );
    p.undo();
    assert!(!p.master_send(child), "one undo takes both back");

    assert!(p.hw_sends(child).is_empty());
    let ch = SendChannels {
        src_first: 2,
        src_count: 2,
        dst_first: 0,
    };
    assert_eq!(p.add_hw_send(child, "Cue", 0.5, true, -0.25, ch), 0);
    assert_eq!(
        p.add_hw_send(child, "Phones", 1.0, false, 0.0, SendChannels::default()),
        1
    );
    p.set_hw_send_mute(child, 1, true);
    p.set_hw_send_phase(child, 1, true);
    p.set_hw_send_tap(child, 1, 2);
    assert_eq!(
        p.hw_sends(child),
        [
            TrackHwSend {
                bus: "Cue".into(),
                gain: 0.5,
                pan: -0.25,
                tap: 1,
                mute: false,
                phase: false,
                src_first: 2,
                src_count: 2,
                dst_first: 0,
            },
            TrackHwSend {
                bus: "Phones".into(),
                gain: 1.0,
                pan: 0.0,
                tap: 2,
                mute: true,
                phase: true,
                src_first: 0,
                src_count: 0,
                dst_first: 0,
            },
        ],
        "in the order set_hw_send_* and remove_hw_send index"
    );
}
