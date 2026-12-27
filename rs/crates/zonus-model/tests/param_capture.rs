//! A running device's own editor edits written to its box (C++ `FxParamCapture`, the model half of
//! `Tests_FxParamCapture`): a gesture is one undo step, a hosted burst is one, a built-in move is
//! its own, an envelope's parameter is not captured, and a hosted parameter's first edit seeds the
//! baseline its undo puts back.

use zonus_box::Uuid;
use zonus_model::automation_curve::AutomationPoint;
use zonus_model::plugin::PluginRef;
use zonus_model::project::{DeviceEdit, Project};
use zonus_model::schema;

use crate::fx_native;

fn value(key: &str, value: f32, from: f32) -> DeviceEdit {
    DeviceEdit::Value {
        key: key.into(),
        value,
        from,
    }
}

fn gesture(key: &str, begin: bool) -> DeviceEdit {
    DeviceEdit::Gesture {
        key: key.into(),
        begin,
    }
}

fn param(p: &Project, d: Uuid, k: &str) -> Option<f64> {
    let b = p.graph().get_box(d)?;
    let k = schema::param_key(k);
    b.has(&k).then(|| b.get(&k).to_double())
}

fn built_in() -> (Project, Uuid) {
    let mut p = fx_native::project();
    let t = p.add_track("T", Uuid::nil());
    let d = p.add_effect(t, "gain");
    p.graph_mut().clear_history();
    (p, d)
}

fn hosted() -> (Project, Uuid) {
    let mut p = Project::new();
    let t = p.add_track("T", Uuid::nil());
    let d = p.add_plugin_effect(t, &PluginRef::new("clap", "some.plugin", "Plug"));
    p.graph_mut().clear_history();
    (p, d)
}

#[test]
fn a_built_in_devices_move_is_its_own_step_and_a_gesture_is_one() {
    let (mut p, d) = built_in();
    p.capture_device_edits(d, &[value("gain", 1.5, 1.0), value("gain", 2.0, 1.5)]);
    assert_eq!(
        param(&p, d, "gain"),
        Some(2.0),
        "plain, as the box keeps it"
    );
    p.undo();
    assert_eq!(
        param(&p, d, "gain"),
        Some(1.5),
        "each move outside a gesture its own step"
    );

    let (mut p, d) = built_in();
    p.capture_device_edits(d, &[gesture("gain", true), value("gain", 0.5, 1.0)]);
    assert_eq!(
        param(&p, d, "gain"),
        Some(1.0),
        "a gesture collects: nothing yet"
    );
    p.capture_device_edits(d, &[value("gain", 0.25, 0.5), gesture("gain", false)]);
    assert_eq!(
        param(&p, d, "gain"),
        Some(0.25),
        "written when it ends, across batches"
    );
    p.undo();
    assert_eq!(param(&p, d, "gain"), Some(1.0), "the whole drag one step");
}

#[test]
fn overlapping_gestures_commit_together_when_the_last_ends() {
    let (mut p, d) = hosted();
    p.capture_device_edits(
        d,
        &[
            gesture("freq", true),
            gesture("q", true),
            value("freq", 0.7, 0.5),
            value("q", 0.2, 0.4),
            gesture("freq", false),
        ],
    );
    assert_eq!(
        param(&p, d, "freq"),
        None,
        "one gesture still open: nothing written"
    );
    p.capture_device_edits(d, &[gesture("q", false)]);
    let got = (param(&p, d, "freq"), param(&p, d, "q"));
    assert_eq!(got, (Some(0.699999988079071), Some(0.20000000298023224)));
    p.undo();
    let back = (param(&p, d, "freq"), param(&p, d, "q"));
    assert_eq!(
        back,
        (Some(0.5), Some(0.4000000059604645)),
        "one step, back to the seeded baselines"
    );
}

#[test]
fn a_hosted_burst_is_one_step_over_the_baseline_it_seeds() {
    let (mut p, d) = hosted();
    p.capture_device_edits(d, &[value("a", 0.9, 0.25), value("b", 0.1, 0.75)]);
    assert_eq!(
        (param(&p, d, "a"), param(&p, d, "b")),
        (Some(0.8999999761581421), Some(0.10000000149011612))
    );
    p.undo();
    assert_eq!(
        (param(&p, d, "a"), param(&p, d, "b")),
        (Some(0.25), Some(0.75)),
        "one step, and its undo restores what the plug-in held before"
    );
}

#[test]
fn a_parameter_an_envelope_drives_is_not_captured() {
    let (mut p, d) = built_in();
    let lane = p.add_automation_lane(d, &schema::param_key("gain"));
    p.set_automation_points(lane, vec![AutomationPoint::new(0, 0.5)]);
    p.capture_device_edits(d, &[value("gain", 2.0, 1.0)]);
    assert_eq!(
        param(&p, d, "gain"),
        Some(1.0),
        "the envelope's, not the hand's"
    );
    p.set_automation_enabled(lane, false);
    p.capture_device_edits(d, &[value("gain", 2.0, 1.0)]);
    assert_eq!(
        param(&p, d, "gain"),
        Some(2.0),
        "switched off, the hand moves it again"
    );
}
