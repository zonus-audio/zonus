//! The model half of `tests/Tests_Automation.cpp`: lanes as children of what they automate, the
//! refusals, the points' one funnel, undo, what reaches the file, and the send key. (The curve's
//! arithmetic and the write passes are the engine's.)

use zonus_box::Uuid;
use zonus_model::automation_curve::{AutomationPoint, BEND, HOLD, MAX_TENSION, ValueRange};
use zonus_model::automation_target::{self as at, AutoMode};
use zonus_model::plugin::PluginRef;
use zonus_model::project::{DeviceRuntime, ParamAxis, Project, RunningState};
use zonus_model::schema::{self, key};

fn pt(pos: i64, value: f64) -> AutomationPoint {
    AutomationPoint::new(pos, value)
}

fn on_box(p: &Project, owner: Uuid) -> Vec<Uuid> {
    p.graph()
        .get_box(owner)
        .map(schema::automation_lanes)
        .unwrap_or_default()
}

/// A runtime whose every device has a 0..10 "level" and a "on" switch, live at 4 and 1.
#[derive(Debug)]
struct Fake;

impl DeviceRuntime for Fake {
    fn running_state(&self, _: &zonus_box::BoxData) -> Option<RunningState> {
        None
    }
    fn whole_state(&self, _: &zonus_box::BoxData) -> Option<RunningState> {
        None
    }
    fn param_axis(&self, _: &zonus_box::BoxData, id: &str) -> Option<ParamAxis> {
        let axis = |end, switch| ParamAxis {
            start: 0.0,
            end,
            interval: 0.0,
            skew: 1.0,
            symmetric: false,
            switch,
        };
        match id {
            "level" => Some(axis(10.0, false)),
            "on" => Some(axis(1.0, true)),
            _ => None,
        }
    }
    fn param_value(&self, _: &zonus_box::BoxData, id: &str) -> Option<f64> {
        match id {
            "level" => Some(4.0),
            "on" => Some(1.0),
            _ => None,
        }
    }
}

#[test]
fn a_lane_is_a_child_of_the_box_it_automates() {
    let mut p = Project::new();
    let t = p.add_track("A", Uuid::nil());
    p.set_track_gain(t, 0.4);
    let lane = p.add_automation_lane(t, key::GAIN);
    assert!(!lane.is_nil() && on_box(&p, t) == [lane]);
    assert!(
        p.automation_key(lane) == key::GAIN
            && p.automation_owner_of(lane) == t
            && p.find_automation_lane(t, key::GAIN) == lane
    );
    let seeded = p.automation_points(lane);
    assert!(
        seeded.len() == 1
            && seeded[0].pos == 0
            && (seeded[0].value - f64::from(0.4_f32)).abs() < 1e-12,
        "{seeded:?}"
    );
    assert!(
        p.add_automation_lane(t, key::GAIN) == lane && on_box(&p, t).len() == 1,
        "asking twice is one lane"
    );
    assert!(p.is_automation_enabled(lane));
}

#[test]
fn a_device_parameter_seeds_from_the_running_device_or_the_box_or_not_at_all() {
    let mut p = Project::new();
    let t = p.add_track("A", Uuid::nil());
    let d = p.add_plugin_effect(t, &PluginRef::new("vst3", "x", "X"));
    p.set_effect_param(d, "cutoff", 0.25);
    let lane = p.add_automation_lane(d, &schema::param_key("cutoff"));
    assert_eq!(p.automation_points(lane)[0].value, 0.25, "from the box");
    let ghost = p.add_automation_lane(d, &schema::param_key("nothing"));
    assert!(
        !ghost.is_nil() && p.automation_points(ghost).is_empty(),
        "no value, no invented point"
    );

    p.set_device_runtime(Some(Box::new(Fake)));
    let live = p.add_automation_lane(d, &schema::param_key("level"));
    assert_eq!(
        p.automation_points(live)[0].value,
        4.0,
        "the running device's value"
    );
}

#[test]
fn the_walk_from_a_track_finds_every_lane_under_it() {
    let mut p = Project::new();
    let t = p.add_track("A", Uuid::nil());
    let tree = p.fx_tree_ids(t)[0];
    let d = p.add_plugin_effect(t, &PluginRef::new("vst3", "x", "X"));
    let lanes = [
        p.add_automation_lane(t, key::GAIN),
        p.add_automation_lane(tree, key::WET),
        p.add_automation_lane(d, key::MIX),
    ];
    assert_eq!(p.track_automation_lanes(t), lanes);
    assert!(lanes.iter().all(|l| p.automation_owner_of_track(*l) == t));
}

#[test]
fn the_refusals_each_with_a_reason() {
    let mut p = Project::new();
    p.ensure_master_track();
    let t = p.add_track("A", Uuid::nil());
    let v = p.add_vca_track("VCA");
    let m = p.master_track().unwrap();
    assert!(p.can_automate(t, key::MUTED).is_ok());
    for (b, k) in [
        (t, at::send_gain_key(Uuid::new_v4())),
        (t, "nonsense".into()),
        (Uuid::nil(), key::GAIN.into()),
        (m, key::PAN.into()),
        (v, key::PAN.into()),
        (t, key::BYPASS.into()),
    ] {
        let why = p.can_automate(b, &k).unwrap_err();
        assert!(!why.is_empty(), "{k}");
    }
    assert!(
        p.can_automate(m, key::GAIN).is_ok()
            && p.can_automate(v, key::GAIN).is_ok()
            && p.can_automate(t, key::PAN).is_ok()
    );
    assert!(p.add_automation_lane(t, "nonsense").is_nil() && on_box(&p, t).is_empty());
    let other = p.add_track("B", Uuid::nil());
    p.add_send(t, other, 1.0, false, 0.0, Default::default());
    assert!(
        p.can_automate(t, &at::send_gain_key(other)).is_ok(),
        "a send that is on the track"
    );
}

#[test]
fn editing_points_goes_through_one_funnel() {
    let mut p = Project::new();
    let t = p.add_track("A", Uuid::nil());
    let lane = p.add_automation_lane(t, key::GAIN);
    p.set_automation_points(lane, vec![pt(0, 0.0), pt(1000, 1.0)]);
    p.add_automation_point(lane, 500, 0.5, 0, 0.0);
    p.add_automation_point(lane, 500, 0.9, 0, 0.0);
    let pts = p.automation_points(lane);
    assert!(
        pts.len() == 3 && pts[1].value == 0.9,
        "an occupied position is replaced"
    );
    p.move_automation_point(lane, 1, 600, 0.6);
    p.set_automation_point_curve(lane, 0, BEND, 5.0);
    assert_eq!(p.automation_points(lane)[0].tension, MAX_TENSION);
    p.remove_automation_point(lane, 1);
    assert_eq!(p.automation_points(lane).len(), 2);
    p.set_automation_points(
        lane,
        vec![pt(0, 0.0), pt(100, 0.1), pt(200, 0.2), pt(300, 0.3)],
    );
    p.remove_automation_points(lane, &[0, 2]);
    assert_eq!(
        p.automation_points(lane)
            .iter()
            .map(|x| x.pos)
            .collect::<Vec<_>>(),
        [100, 300]
    );
    p.set_automation_points(lane, vec![pt(0, 0.0)]);
    p.move_automation_points(lane, &[0], -5000, 0.0);
    assert_eq!(p.automation_points(lane)[0].pos, 0, "not off the front");

    let pan = p.add_automation_lane(t, key::PAN);
    p.set_automation_points(pan, vec![pt(0, -1.0), pt(100, 1.0)]);
    p.move_automation_points(pan, &[0, 1], 0, 5.0);
    assert!(
        p.automation_points(pan).iter().all(|x| x.value == 1.0),
        "clamped on the way in"
    );
    p.set_fader_range(Some(ValueRange::linear(0.0, 2.0)));
    p.set_automation_points(lane, vec![pt(0, 9.0)]);
    assert_eq!(
        p.automation_points(lane)[0].value,
        2.0,
        "a fader's ceiling is the application's"
    );
}

#[test]
fn a_switch_stays_a_switch() {
    let mut p = Project::new();
    p.set_device_runtime(Some(Box::new(Fake)));
    let t = p.add_track("A", Uuid::nil());
    let d = p.add_plugin_effect(t, &PluginRef::new("vst3", "x", "X"));
    let mute = p.add_automation_lane(t, key::MUTED);
    p.set_automation_points(mute, vec![pt(0, 0.2), pt(100, 0.7)]);
    let m = p.automation_points(mute);
    assert!(m[0].value == 0.0 && m[1].value == 1.0 && m.iter().all(|x| x.curve == HOLD));
    let on = p.add_automation_lane(d, &schema::param_key("on"));
    p.set_automation_points(on, vec![pt(0, 0.6), pt(10, 7.0)]);
    assert!(
        p.automation_points(on)
            .iter()
            .all(|x| x.value == 1.0 && x.curve == HOLD)
    );
    let level = p.add_automation_lane(d, &schema::param_key("level"));
    p.set_automation_points(level, vec![pt(0, 12.0)]);
    assert_eq!(
        p.automation_points(level)[0].value,
        10.0,
        "clamped to the device's own axis"
    );
}

#[test]
fn one_gesture_one_undo_step() {
    let mut p = Project::new();
    let t = p.add_track("A", Uuid::nil());
    let lane = p.add_automation_lane(t, key::GAIN);
    p.undo();
    assert!(on_box(&p, t).is_empty());
    p.redo();
    assert!(on_box(&p, t) == [lane] && p.automation_points(lane).len() == 1);
    p.set_automation_points(lane, vec![pt(0, 0.0), pt(100, 0.1), pt(200, 0.2)]);
    p.move_automation_points(lane, &[0, 1, 2], 10, 0.0);
    p.undo();
    assert_eq!(p.automation_points(lane)[0].pos, 0);
    assert!(p.remove_automation_lane(lane) && on_box(&p, t).is_empty());
    p.undo();
    assert!(on_box(&p, t) == [lane] && p.automation_points(lane).len() == 3);
}

#[test]
fn arming_and_showing_a_lane_are_not_edits() {
    let mut p = Project::new();
    let t = p.add_track("A", Uuid::nil());
    let lane = p.add_automation_lane(t, key::GAIN);
    p.set_automation_points(lane, vec![pt(0, 0.5)]);
    assert_eq!(p.automation_mode(lane), AutoMode::Read);
    let mark = p.graph().history_mark();
    p.set_automation_mode(lane, AutoMode::Write);
    p.set_automation_lane_shown(lane, false);
    p.set_automation_lane_in_track(lane, true);
    p.set_automation_lane_height(lane, 80);
    assert_eq!(p.graph().history_mark(), mark, "view state");
    assert!(
        p.automation_mode(lane) == AutoMode::Write
            && !p.is_automation_lane_shown(lane)
            && p.automation_lane_height(lane) == 80
    );
    assert!(!p.is_automation_reading_now(t, key::GAIN), "not in Read");
    assert_eq!(p.move_all_automation_lanes_to_own_lanes(), 1);

    p.set_automation_enabled(lane, false);
    assert!(!p.is_automation_enabled(lane));
    p.undo();
    assert!(
        p.is_automation_enabled(lane),
        "undoable, and a void key reads as on"
    );
    assert!(
        p.graph()
            .get_box(lane)
            .unwrap()
            .get(key::AUTO_ENABLED)
            .is_void()
    );
    p.set_automation_source_cc(lane, 74);
    p.set_automation_colour(lane, 0xff00_ff00);
    assert!(p.automation_source_cc(lane) == 74 && p.automation_colour(lane) == 0xff00_ff00);
    p.set_automation_source_cc(lane, 300);
    assert_eq!(p.automation_source_cc(lane), -1);
}

#[test]
fn taller_or_shorter_moves_every_shown_lane() {
    let mut p = Project::new();
    let (a, b) = (p.add_track("A", Uuid::nil()), p.add_track("B", Uuid::nil()));
    let lanes = [
        p.add_automation_lane(a, key::GAIN),
        p.add_automation_lane(a, key::PAN),
        p.add_automation_lane(b, key::GAIN),
    ];
    for l in lanes {
        p.set_automation_lane_height(l, 60);
    }
    assert_eq!(p.nudge_automation_lane_heights(&[a], 12, 28, 300, 58), 2);
    assert!(p.automation_lane_height(lanes[0]) == 72 && p.automation_lane_height(lanes[2]) == 60);
    assert_eq!(p.nudge_automation_lane_heights(&[], -12, 28, 300, 58), 3);
    p.nudge_automation_lane_heights(&[], -1000, 28, 300, 58);
    assert_eq!(
        p.nudge_automation_lane_heights(&[], -12, 28, 300, 58),
        0,
        "all at the minimum"
    );
}

#[test]
fn what_reaches_the_file() {
    let mut p = Project::new();
    let t = p.add_track("A", Uuid::nil());
    let lane = p.add_automation_lane(t, key::GAIN);
    p.set_automation_points(
        lane,
        vec![
            pt(0, 0.25),
            AutomationPoint {
                pos: 480,
                value: 0.75,
                curve: HOLD,
                tension: 0.0,
            },
            AutomationPoint {
                pos: 960,
                value: 0.5,
                curve: BEND,
                tension: -0.25,
            },
        ],
    );
    let stored = p.graph().get_box(lane).unwrap().get(key::AUTO_POINTS);
    let arr = stored.as_array().unwrap();
    assert!(
        !arr[0].has_property("curve") && !arr[0].has_property("tension"),
        "defaults left out"
    );
    assert!(arr[1].get("curve").to_int() == HOLD && arr[2].get("tension").to_double() == -0.25);

    let mut q = Project::new();
    q.ensure_master_track();
    let t = q.add_track("A", Uuid::nil());
    q.add_plugin_effect(t, &PluginRef::new("vst3", "x", "X"));
    let json = zonus_box::json::to_string(&q.graph().to_value(), zonus_box::json::Spacing::Compact);
    assert!(
        !json.contains("autoKey") && !json.contains("\"automation\""),
        "a project without automation carries no key"
    );
}

#[test]
fn the_send_key_parses_in_one_place() {
    let target = Uuid::new_v4();
    assert_eq!(
        at::parse_send(&at::send_gain_key(target)),
        Some((target, at::GAIN_FIELD))
    );
    assert_eq!(
        at::parse_send(&at::send_pan_key(target)),
        Some((target, at::PAN_FIELD))
    );
    assert_eq!(
        at::parse_send(&at::send_mute_key(target)),
        Some((target, at::MUTE_FIELD))
    );
    assert_eq!(at::parse_send("send.not-a-uuid.gain"), None);
    assert_eq!(
        at::parse_send(&format!("send.{}.pre", zonus_box::uuid_to_string(target))),
        None
    );
    assert_eq!(at::parse_send(key::GAIN), None);
    assert!(at::is_device_param(&schema::param_key("cutoff")) && !at::is_device_param(key::MIX));
    assert_eq!(
        [
            at::parse_cc("cc.74"),
            at::parse_cc("cc.128"),
            at::parse_cc("cc.banana"),
            at::parse_cc("cc.")
        ],
        [74, -1, -1, -1]
    );
}

#[test]
fn a_send_move_under_a_reading_envelope_is_not_committed() {
    use zonus_model::sendedit;
    let mut p = Project::new();
    let (a, b) = (p.add_track("A", Uuid::nil()), p.add_track("B", Uuid::nil()));
    p.add_send(a, b, 0.5, false, 0.0, Default::default());
    assert!(sendedit::commit_gain(&mut p, a, 0, 0.6) && p.sends(a)[0].gain == 0.6);
    let lane = p.add_automation_lane(a, &at::send_gain_key(b));
    assert!(
        !sendedit::gain_is_reading(&p, a, 0),
        "a send lane starts empty (the box has no value under its key)"
    );
    p.set_automation_points(lane, vec![pt(0, 0.3)]);
    assert!(
        sendedit::gain_is_reading(&p, a, 0) && !sendedit::commit_gain(&mut p, a, 0, 0.9),
        "the envelope has it"
    );
    assert_eq!(p.sends(a)[0].gain, 0.6);
    p.set_automation_mode(lane, AutoMode::Touch);
    assert!(
        sendedit::commit_gain(&mut p, a, 0, 0.9),
        "in a write mode the hand is the truth"
    );
    assert!(!sendedit::commit_pan(&mut p, a, 3, 0.1) && sendedit::commit_mute(&mut p, a, 0, true));
}

/// A runtime whose devices run as "Amp", with a "level" it calls "Level".
#[derive(Debug)]
struct Named;

impl DeviceRuntime for Named {
    fn running_state(&self, _: &zonus_box::BoxData) -> Option<RunningState> {
        None
    }
    fn whole_state(&self, _: &zonus_box::BoxData) -> Option<RunningState> {
        None
    }
    fn param_name(&self, _: &zonus_box::BoxData, id: &str) -> Option<String> {
        (id == "level").then(|| "Level".to_string())
    }
    fn processor(&self, _: &zonus_box::BoxData) -> Option<zonus_model::project::ProcessorFacts> {
        Some(zonus_model::project::ProcessorFacts {
            name: "Amp".into(),
            ..Default::default()
        })
    }
}

/// C++ `getDeviceDisplayName`: a hosted plug-in by the name on its box; a built-in device, whose
/// box carries only its registry id, by its running processor, else that id. A parameter's own
/// name is the running device's; none while it does not run or has no such parameter.
#[test]
fn a_device_is_named_by_its_box_else_its_running_processor_else_its_id() {
    let mut p = crate::fx_native::project();
    let t = p.add_track("A", Uuid::nil());
    let native = p.add_effect(t, "gain");
    let hosted = p.add_plugin_effect(t, &PluginRef::new("clap", "some.vst3", "Big Synth"));
    let named_on_box = |p: &Project, d| p.graph().get_box(d).unwrap().get(key::NAME).to_text();
    assert_eq!(
        named_on_box(&p, native),
        "",
        "a built-in device's box carries no name"
    );
    assert_eq!(p.device_display_name(native), "gain", "not running: its id");
    assert_eq!(
        p.device_param_name(native, "level"),
        None,
        "not running: no name"
    );
    p.set_device_runtime(Some(Box::new(Named)));
    assert_eq!(
        p.device_display_name(native),
        "Amp",
        "running: its processor's name"
    );
    assert_eq!(
        p.device_display_name(hosted),
        "Big Synth",
        "the box's name first"
    );
    assert_eq!(
        p.device_param_name(native, "level").as_deref(),
        Some("Level")
    );
    assert_eq!(
        p.device_param_name(native, "gone"),
        None,
        "no such parameter"
    );
    assert_eq!(p.device_display_name(t), "", "a track is not a device");
}

/// A runtime whose devices all run as themselves; `midi` says whether they take MIDI.
#[derive(Debug)]
struct Taking {
    midi: bool,
}

impl DeviceRuntime for Taking {
    fn running_state(&self, _: &zonus_box::BoxData) -> Option<RunningState> {
        None
    }
    fn whole_state(&self, _: &zonus_box::BoxData) -> Option<RunningState> {
        None
    }
    fn running(&self, _: &zonus_box::BoxData) -> Option<bool> {
        Some(false)
    }
    fn processor(&self, _: &zonus_box::BoxData) -> Option<zonus_model::project::ProcessorFacts> {
        Some(zonus_model::project::ProcessorFacts {
            accepts_midi: self.midi,
            ..Default::default()
        })
    }
}

/// C++ `Track::hasMidiDestination`: a controller's envelope is unrouted unless the track's output
/// port RESOLVED on this machine (the app reports which are open) or a running device in its
/// chains takes MIDI.
#[test]
fn a_controller_lane_is_unrouted_unless_its_port_resolved_or_a_device_takes_midi() {
    let mut p = Project::new();
    p.set_device_runtime(Some(Box::new(Taking { midi: false })));
    let t = p.add_track("Synth out", Uuid::nil());
    let lane = p.add_automation_lane(t, &at::cc_key(74));
    let pan = p.add_automation_lane(t, schema::key::PAN);
    assert!(!lane.is_nil() && !pan.is_nil());
    let unrouted = |p: &Project| {
        (
            p.is_automation_unrouted(lane),
            p.is_automation_unrouted(pan),
        )
    };

    assert_eq!(unrouted(&p), (true, false), "no port named, none open");

    p.set_track_midi_output(t, "Synth");
    p.set_open_midi_outputs(vec!["Synth".to_string()]);
    assert_eq!(
        unrouted(&p),
        (false, false),
        "port named and open: {:?}",
        p.open_midi_outputs()
    );

    p.set_open_midi_outputs(vec!["Other".to_string()]);
    assert_eq!(
        unrouted(&p),
        (true, false),
        "port named but absent: open {:?}",
        p.open_midi_outputs()
    );

    p.set_open_midi_outputs(vec!["Other".to_string(), "Synth".to_string()]);
    assert_eq!(
        unrouted(&p),
        (false, false),
        "the port appears later: open {:?}",
        p.open_midi_outputs()
    );

    p.set_open_midi_outputs(Vec::new());
    assert_eq!(unrouted(&p), (true, false), "and goes again");

    // A device taking MIDI is a destination whether or not the port is there.
    let synth = p.add_plugin_effect(t, &PluginRef::new("vst3", "synth", "Synth"));
    assert!(!synth.is_nil(), "a device in the chain");
    p.set_device_runtime(Some(Box::new(Taking { midi: true })));
    assert_eq!(
        unrouted(&p),
        (false, false),
        "absent port, but a running device in the chain takes MIDI"
    );
    p.set_device_runtime(Some(Box::new(Taking { midi: false })));
    assert_eq!(unrouted(&p), (true, false), "the same device taking none");
}
