//! `tests/Tests_AutomationWrite.cpp`, the parts with no controller: thinning keeps the shape, a
//! merge touches only what the pass covered, which mode writes when, Touch gives the control back
//! and Latch holds it -- and the pump that is Latch's and Write's hand; and a lane written by a MIDI
//! controller, whose "held" is "something arrived in the last quarter second" (the engine half,
//! the controller captured from a track's routing, is `zonus-engine/tests/automation_cc_write.rs`).

use zonus_box::Uuid;
use zonus_model::automation_curve::{AutomationCurve, AutomationPoint};
use zonus_model::automation_target::AutoMode;
use zonus_model::automation_write::{merge_write, should_write, thin};
use zonus_model::project::{CC_HELD_FOR_MS, CcReading, Project};
use zonus_model::schema::key;

fn pt(pos: i64, value: f64) -> AutomationPoint {
    AutomationPoint::new(pos, value)
}

fn close(a: f64, b: f64) -> bool {
    (a - b).abs() < 1.0e-6
}

fn ramp(from: i64, to: i64, v0: f64, v1: f64, count: usize) -> Vec<AutomationPoint> {
    (0..count)
        .map(|i| {
            let u = if count > 1 {
                i as f64 / (count - 1) as f64
            } else {
                0.0
            };
            pt(from + (u * (to - from) as f64) as i64, v0 + u * (v1 - v0))
        })
        .collect()
}

fn worst_error(original: &[AutomationPoint], thinned: &[AutomationPoint]) -> f64 {
    let c = AutomationCurve::new(thinned.to_vec());
    original
        .iter()
        .map(|p| (c.value_at(p.pos) - p.value).abs())
        .fold(0.0, f64::max)
}

#[test]
fn thinning_keeps_the_shape_not_the_samples() {
    let line = ramp(0, 48000, 0.0, 1.0, 500);
    let thin_line = thin(&line, 0.001);
    assert_eq!(thin_line.len(), 2, "a straight sweep thins to its two ends");
    assert_eq!(
        (thin_line[0].pos, thin_line[1].pos),
        (0, 48000),
        "and they are the ends, so the pass still covers what it covered"
    );

    let wiggle: Vec<_> = (0..400)
        .map(|i| pt(i * 100, 0.5 + 0.4 * (i as f64 * 0.05).sin()))
        .collect();
    let thin_wiggle = thin(&wiggle, 0.01);
    assert!(
        thin_wiggle.len() < wiggle.len() / 4,
        "a curve thins hard too: {} -> {}",
        wiggle.len(),
        thin_wiggle.len()
    );
    let err = worst_error(&wiggle, &thin_wiggle);
    assert!(
        err <= 0.01 + 1.0e-9,
        "every sample within tolerance, worst {err}"
    );
    assert!(
        thin(&wiggle, 0.2).len() < thin_wiggle.len(),
        "looser keeps fewer"
    );
    assert_eq!(
        thin(&wiggle, 0.0).len(),
        wiggle.len(),
        "zero keeps them all"
    );
    assert_eq!(thin(&[pt(0, 0.0), pt(10, 1.0)], 0.5).len(), 2);
}

#[test]
fn a_pass_overwrites_what_it_covered_and_nothing_else() {
    let existing = [
        pt(0, 0.1),
        pt(1000, 0.2),
        pt(5000, 0.5),
        pt(9000, 0.9),
        pt(12000, 1.0),
    ];
    let pass = [pt(4000, 0.0), pt(10000, 0.0)];
    let merged = merge_write(&existing, &pass);
    let c = AutomationCurve::new(merged.clone());
    assert_eq!(
        (c.value_at(0), c.value_at(1000)),
        (0.1, 0.2),
        "before survives"
    );
    assert_eq!(c.value_at(12000), 1.0, "after survives");
    assert_eq!((c.value_at(4000), c.value_at(10000)), (0.0, 0.0));
    assert!(
        c.value_at(5000).abs() < 1.0e-9,
        "0.5 at 5000 replaced, not blended"
    );
    assert!(
        merged.iter().all(|p| p.pos <= 4000 || p.pos >= 10000),
        "no old point inside the span: {merged:?}"
    );
    assert_eq!(merge_write(&existing, &[]).len(), existing.len());
    assert_eq!(merge_write(&[], &pass).len(), pass.len());
}

#[test]
fn a_comb_survives_thinning_so_a_pass_has_one_source() {
    let comb: Vec<_> = (0..40)
        .map(|i| pt(i * 100, if i % 2 == 1 { 1.0 } else { 0.2 }))
        .collect();
    let n = thin(&comb, 0.05).len();
    assert!(
        n > 30,
        "a two-source pass is a comb, not a curve: {n} of 40 kept"
    );
}

#[test]
fn which_mode_writes_when() {
    for m in [
        AutoMode::Read,
        AutoMode::Touch,
        AutoMode::Latch,
        AutoMode::Write,
    ] {
        assert!(
            !should_write(m, false, true, true),
            "stopped: {m:?} writes nothing"
        );
    }
    assert!(!should_write(AutoMode::Read, true, true, true));
    assert!(should_write(AutoMode::Touch, true, true, false));
    assert!(!should_write(AutoMode::Touch, true, false, true));
    assert!(should_write(AutoMode::Latch, true, true, false));
    assert!(should_write(AutoMode::Latch, true, false, true));
    assert!(!should_write(AutoMode::Latch, true, false, false));
    assert!(should_write(AutoMode::Write, true, false, false));
}

fn lane_on(p: &mut Project, t: Uuid, k: &str, seed: f64, mode: AutoMode) -> Uuid {
    let lane = p.add_automation_lane(t, k);
    p.set_automation_points(lane, vec![pt(0, seed)]);
    p.set_automation_mode(lane, mode);
    lane
}

#[test]
fn touch_gives_the_control_back_and_latch_holds_it() {
    let mut p = Project::new();
    let t = p.add_track("A", Uuid::nil());
    let lane = lane_on(&mut p, t, key::PAN, 0.0, AutoMode::Touch);
    assert!(p.begin_automation_write(lane));
    for i in 0..=10 {
        p.write_automation_value(lane, 1000 + i * 100, 0.8);
    }
    assert!(p.end_automation_write(lane), "the pass commits");
    let after = p.automation_curve(lane);
    assert!(close(after.value_at(1500), 0.8), "{}", after.value_at(1500));
    assert!(
        close(after.value_at(5000), 0.0),
        "past the release the envelope is back: {}",
        after.value_at(5000)
    );
    let last = after.points().last().map(|q| q.pos);
    assert!(
        last <= Some(2001),
        "the return a sample past the pass: {last:?}"
    );

    let latched = lane_on(&mut p, t, key::WIDTH, 1.0, AutoMode::Latch);
    p.begin_automation_write(latched);
    for i in 0..=10 {
        p.write_automation_value(latched, 1000 + i * 100, 1.6);
    }
    p.end_automation_write(latched);
    let v = p.automation_curve(latched).value_at(5000);
    assert!(close(v, 1.6), "Latch holds what it was left at: {v}");
}

#[test]
fn an_open_pass_stands_the_envelope_aside() {
    let mut p = Project::new();
    let t = p.add_track("A", Uuid::nil());
    let lane = lane_on(&mut p, t, key::PAN, 0.0, AutoMode::Read);
    assert!(p.is_automation_reading_now(t, key::PAN));
    p.set_automation_mode(lane, AutoMode::Touch);
    p.begin_automation_write(lane);
    assert!(
        p.is_writing_automation(lane),
        "open from the grab, before any sample"
    );
    // Back in Read with the pass still open (the mode changed mid-pass): still not reading.
    p.set_automation_mode(lane, AutoMode::Read);
    assert!(
        !p.is_automation_reading_now(t, key::PAN),
        "an open pass has the wheel"
    );
    p.set_automation_mode(lane, AutoMode::Touch);

    let depth = p.graph().history_mark();
    assert!(p.end_automation_write(lane), "it was open");
    assert!(!p.is_writing_automation(lane));
    assert_eq!(
        p.graph().history_mark(),
        depth,
        "a touch that never moved commits nothing"
    );
}

#[test]
fn a_loop_wrap_starts_the_run_again_and_one_position_keeps_the_later_value() {
    let mut p = Project::new();
    let t = p.add_track("A", Uuid::nil());
    let lane = lane_on(&mut p, t, key::PAN, 0.0, AutoMode::Latch);
    p.begin_automation_write(lane);
    p.write_automation_value(lane, 5000, 0.1);
    p.write_automation_value(lane, 6000, 0.2);
    p.write_automation_value(lane, 1000, 0.3); // the transport looped back
    p.write_automation_value(lane, 2000, 0.4);
    p.write_automation_value(lane, 2000, 0.5); // two samples in one block
    p.end_automation_write(lane);
    let pts = p.automation_points(lane);
    let got: Vec<_> = pts.iter().map(|q| (q.pos, q.value)).collect();
    assert_eq!(got, vec![(0, 0.0), (1000, 0.3), (2000, 0.5)], "{got:?}");
}

#[test]
fn a_grab_inside_an_open_pass_keeps_what_was_written() {
    let mut p = Project::new();
    let t = p.add_track("A", Uuid::nil());
    let lane = lane_on(&mut p, t, key::PAN, 0.0, AutoMode::Write);
    assert!(p.begin_automation_write(lane));
    p.write_automation_value(lane, 1000, -0.5);
    assert!(!p.begin_automation_write(lane), "already open");
    p.write_automation_value(lane, 3000, 0.5);
    p.end_automation_write(lane);
    let v = p.automation_curve(lane).value_at(2000);
    assert!(
        close(v, 0.0),
        "both halves of the pass are there: {v} at 2000"
    );
}

#[test]
fn the_pump_is_the_hand_for_latch_and_write_and_stopping_commits() {
    let mut p = Project::new();
    let t = p.add_track("A", Uuid::nil());
    let write = lane_on(&mut p, t, key::PAN, 0.0, AutoMode::Write);
    let touch = lane_on(&mut p, t, key::WIDTH, 1.0, AutoMode::Touch);
    let latch = lane_on(&mut p, t, key::GAIN, 1.0, AutoMode::Latch);

    let live = |_: Uuid, k: &str| (k == key::PAN).then_some(0.25);
    assert!(
        !p.pump_automation_writes(0, false, &live),
        "stopped: nothing opens"
    );
    assert!(
        p.pump_automation_writes(1000, true, &live),
        "Write arms itself"
    );
    assert!(p.is_writing_automation(write));
    assert!(
        !p.is_writing_automation(touch),
        "Touch is the control's own"
    );
    assert!(!p.is_writing_automation(latch), "Latch waits for a touch");

    p.begin_automation_write(latch); // the hand grabbed the fader
    assert!(
        !p.pump_automation_writes(2000, true, &live),
        "nothing new opened"
    );
    assert!(!p.pump_automation_writes(3000, true, &live));

    let before = p.graph().history_mark();
    assert!(
        p.pump_automation_writes(3000, false, &live),
        "stopping closes"
    );
    assert!(p.open_write_lanes().is_empty());
    assert_ne!(p.graph().history_mark(), before, "and commits");
    let v = p.automation_curve(write).value_at(2500);
    assert!(close(v, 0.25), "Write recorded the live value: {v}");
    let g = p.automation_curve(latch).value_at(2500);
    assert!(
        close(g, f64::from(p.track_gain(t))),
        "Latch fell back to the box with no live value: {g}"
    );
}

/// C++ `pumpCcWrittenLane`: a knob has no release, so Touch ends when it goes quiet and Latch keeps
/// the pass to the stop; a pass is written in the lane's own units; a controller that has not
/// spoken yet writes nothing.
#[test]
fn a_knob_has_no_release_so_quiet_is_letting_go() {
    let mut p = Project::new();
    p.set_sample_rate(48000.0);
    let t = p.add_track("A", Uuid::nil());
    let touch = lane_on(&mut p, t, key::PAN, 0.0, AutoMode::Touch);
    let latch = lane_on(&mut p, t, key::WIDTH, 1.0, AutoMode::Latch);
    p.set_automation_source_cc(touch, 74);
    p.set_automation_source_cc(latch, 75);
    let reading = std::cell::Cell::new(CcReading {
        value: -1,
        stamp: 0,
    });
    let read = |_| Some(reading.get());

    assert!(
        !p.pump_cc_written_lanes(0, true, &read, 0),
        "still: nothing"
    );
    reading.set(CcReading {
        value: 127,
        stamp: 1,
    });
    p.pump_cc_written_lanes(512, true, &read, 10);
    assert!(p.is_writing_automation(touch) && p.is_writing_automation(latch));
    let v = p.open_write_points(touch).last().unwrap().value;
    assert!(
        (v - 1.0).abs() < 1e-9,
        "127 is hard right in pan's -1..1: {v}"
    );

    // Quiet for longer than a hand takes between two messages.
    p.pump_cc_written_lanes(1024, true, &read, 10 + CC_HELD_FOR_MS + 1);
    assert!(
        !p.is_writing_automation(touch),
        "Touch let go when the knob went quiet"
    );
    assert!(p.is_writing_automation(latch), "Latch keeps it");
    assert!(!p.automation_points(touch).is_empty());

    p.pump_cc_written_lanes(2048, false, &read, 1000);
    assert!(!p.is_writing_automation(latch), "the stop commits");
}
