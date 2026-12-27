//! The app's painted knobs catch on their default as zonus-ui's knobs do (2 % of the travel):
//! a pan on the centre, a level on unity, a stereo width on normal.

use zonus_app_core::mixer::Mixer;
use zonus_app_core::send_level::{dragged, dragged_knob, to_proportion};
use zonus_app_core::strip_math::{KNOB_CATCH, caught, dragged_pan};

#[test]
fn a_value_within_the_catch_of_its_default_is_put_on_it() {
    assert_eq!(KNOB_CATCH, 0.02, "zonus-ui's detent");
    // A pan's travel is 2 wide: the catch is 0.04 either side of the centre.
    assert_eq!(caught(0.039, 0.0, 2.0), 0.0);
    assert_eq!(caught(-0.039, 0.0, 2.0), 0.0);
    assert_eq!(caught(0.041, 0.0, 2.0), 0.041);
}

#[test]
fn a_pan_drag_catches_on_the_centre_and_lets_go_past_it() {
    // 120 px for the whole sweep: 1 px is 1/60 of a pan.
    let near = dragged_pan(-0.1, 5.0, 120.0);
    println!("from L10 up 5 px: {near}");
    assert_eq!(near, 0.0, "-0.1 + 0.083 = -0.017, caught");
    let past = dragged_pan(-0.1, 9.0, 120.0);
    println!("from L10 up 9 px: {past}");
    assert!(
        (past - 0.05).abs() < 1e-6,
        "-0.1 + 0.15 = 0.05, free: {past}"
    );
    assert_eq!(dragged_pan(0.9, 60.0, 120.0), 1.0, "clamped at the end");
}

#[test]
fn a_level_knob_catches_on_unity_and_a_send_slot_drag_does_not() {
    let unity = to_proportion(1.0);
    // Find a start just under unity: one percent of the travel below it.
    let start = zonus_app_core::send_level::from_proportion(unity - 0.01);
    let knob = dragged_knob(start, 0, 160);
    let slot = dragged(start, 0, 160);
    println!("1 % under unity: knob {knob}, slot {slot}");
    assert_eq!(knob, 1.0, "caught on 0 dB");
    assert!(slot < 1.0, "the slot keeps its value: {slot}");
    let far = zonus_app_core::send_level::from_proportion(unity - 0.05);
    assert!(
        dragged_knob(far, 0, 160) < 1.0,
        "5 % under unity is not caught"
    );
}

#[test]
fn a_stereo_width_drag_catches_on_normal() {
    let near = Mixer::dragged_stereo_width(0.95, 1.0);
    println!("from 95 % up 1 px: {near}");
    assert_eq!(near, 1.0, "0.95 + 0.0167, within 0.04 of normal");
    let past = Mixer::dragged_stereo_width(0.9, 1.0);
    assert!((past - (0.9 + 2.0 / 120.0)).abs() < 1e-6, "{past}");
}
