//! Delete in the strip pressed last (C++ `MarkerLane`, `TempoLane`, `AutomationLane::keyPressed`)
//! and the strips' double clicks (`mouseDoubleClick`): a tempo point (⌥ a jump), ⌥ ramp/jump, an
//! envelope point, ⌥ hold/linear, a clip's gain back to 0 dB.

use zonus_app_core::arrangement::{Arrangement, ClipKind};
use zonus_app_core::clip_commands::{KeyFocus, delete_in_strip, reset_gain};
use zonus_app_core::point_lane::ClickMods;
use zonus_app_core::view_state::ViewState;
use zonus_box::Uuid;
use zonus_model::automation_curve::{AutomationPoint, HOLD, LINEAR};
use zonus_model::project::Project;
use zonus_model::schema::key;

const SR: i64 = 48000;
const H: f32 = 38.0;

fn fx() -> (Project, ViewState, Arrangement, Uuid) {
    let mut p = Project::new();
    p.set_sample_rate(SR as f64);
    p.set_tempo(120.0);
    let t = p.add_track("A", Uuid::nil());
    p.graph_mut().clear_history();
    let mut v = ViewState::default();
    v.set_meter_map(p.meter_map());
    let mut a = Arrangement::default();
    a.refresh(&p, &v);
    a.set_size(&v, 800.0, 400.0);
    (p, v, a, t)
}

#[test]
fn delete_takes_the_focused_strips_selection_and_leaves_the_clips_to_the_lanes() {
    let (mut p, mut v, _, t) = fx();
    p.add_marker(SR, "A", 0, 0);
    p.add_marker(2 * SR, "B", 0, 0);
    p.add_tempo_point(4.0, 100.0, false);
    let lane = p.add_automation_lane(t, key::GAIN);
    p.set_automation_points(
        lane,
        vec![AutomationPoint::new(0, 1.0), AutomationPoint::new(SR, 0.5)],
    );
    assert_eq!(delete_in_strip(&mut p, &mut v, KeyFocus::Lanes), None);
    assert_eq!(
        delete_in_strip(&mut p, &mut v, KeyFocus::Markers),
        None,
        "nothing selected"
    );
    v.select_marker(1);
    assert_eq!(
        delete_in_strip(&mut p, &mut v, KeyFocus::Markers),
        Some(true)
    );
    assert_eq!(p.markers().markers().len(), 1);
    v.select_tempo_point(1);
    assert_eq!(delete_in_strip(&mut p, &mut v, KeyFocus::Tempo), Some(true));
    assert_eq!(p.tempo_map().points().len(), 1);
    v.select_automation_point(lane, 1);
    assert_eq!(
        delete_in_strip(&mut p, &mut v, KeyFocus::Envelope(Uuid::nil())),
        None,
        "another lane"
    );
    assert_eq!(
        delete_in_strip(&mut p, &mut v, KeyFocus::Envelope(lane)),
        Some(true)
    );
    assert_eq!(p.automation_points(lane).len(), 1);
}

#[test]
fn a_tempo_double_click_adds_a_ramp_or_with_alt_a_jump_and_alt_on_a_point_flips_it() {
    let (mut p, v, a, _) = fx();
    let alt = ClickMods {
        toggle_shape: true,
        ..Default::default()
    };
    // x 112 is beat 4 at 28 px a beat.
    assert!(a.tempo_double_click(&mut p, &v, 112.0, 5.0, H, ClickMods::default()));
    let pt = p.tempo_map().points()[1];
    assert_eq!(
        (pt.beat, pt.bpm, pt.ramp),
        (4.0, 120.0, true),
        "the tempo there, a ramp"
    );
    assert!(a.tempo_double_click(&mut p, &v, 224.0, 5.0, H, alt));
    assert!(!p.tempo_map().points()[2].ramp, "⌥: a jump");
    // On the first added point (y 22 is 120 BPM), ⌥ flips it.
    assert!(a.tempo_double_click(&mut p, &v, 112.0, 22.0, H, alt));
    assert!(!p.tempo_map().points()[1].ramp);
    assert!(
        !a.tempo_double_click(&mut p, &v, 112.0, 22.0, H, ClickMods::default()),
        "plain: nothing"
    );
}

#[test]
fn an_envelope_double_click_adds_a_point_on_the_curve_and_alt_flips_hold() {
    let (mut p, mut v, mut a, t) = fx();
    let lane = p.add_automation_lane(t, key::PAN);
    p.set_automation_points(
        lane,
        vec![
            AutomationPoint::new(0, -1.0),
            AutomationPoint::new(4 * SR, 1.0),
        ],
    );
    v.set_meter_map(p.meter_map());
    a.refresh(&p, &v);
    let (band, band_y) = (0..400)
        .find_map(|y| a.envelope_band_at(&v, y as f32).map(|b| (b, y as f32)))
        .expect("the pan band");
    let mid_y = band_y + 20.0;
    let free = ClickMods {
        select_toggle: true,
        free_place: true,
        ..Default::default()
    };
    assert!(a.envelope_double_click(&mut p, &v, band, 112.0, mid_y, free));
    let pts = p.automation_points(lane);
    assert_eq!(pts.len(), 3, "a point");
    assert!(
        (pts[1].value - 0.0).abs() < 0.05,
        "on the curve, half way: {}",
        pts[1].value
    );
    let alt = ClickMods {
        toggle_shape: true,
        ..Default::default()
    };
    // The first point sits at x 0 at the band's bottom (-1).
    let y_first = {
        let (scene, _) = a.envelopes(&p, &v);
        let e = scene
            .envelopes
            .iter()
            .find(|e| e.lane == lane)
            .unwrap()
            .clone();
        e.y + e.nodes[0].y
    };
    assert!(a.envelope_double_click(&mut p, &v, band, 0.0, y_first, alt));
    assert_eq!(p.automation_points(lane)[0].curve, HOLD);
    assert!(a.envelope_double_click(&mut p, &v, band, 0.0, y_first, alt));
    assert_eq!(p.automation_points(lane)[0].curve, LINEAR, "and back");
}

#[test]
fn a_clips_gain_resets_by_kind() {
    let (mut p, _, _, t) = fx();
    let cg = p.add_comp_group(t, 0, SR);
    p.set_comp_gain(cg, 0.5);
    reset_gain(&mut p, cg, ClipKind::Comp);
    let b = p.graph().get_box(cg).unwrap();
    assert_eq!(b.get(key::GAIN).to_double(), 1.0);
}
