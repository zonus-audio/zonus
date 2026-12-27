//! Automation envelopes in the arrangement: the bands a track's block grows by (the C++
//! `automationBands`), and what each band draws -- on the axis the curve is played on.

use zonus_app_core::arrangement::Arrangement;
use zonus_app_core::arrangement_envelopes::display_name;
use zonus_app_core::strip_math::fader_axis;
use zonus_app_core::track_layout::{AUTO_LANE_HEIGHT_DEFAULT, DEFAULT_TRACK_HEIGHT, TrackRows};
use zonus_app_core::view_state::ViewState;
use zonus_box::Uuid;
use zonus_model::automation_curve::{AutomationPoint, HOLD};
use zonus_model::automation_target::AutoMode;
use zonus_model::project::Project;
use zonus_model::schema::key;

const SR: f64 = 48000.0;

struct Fx {
    p: Project,
    track: Uuid,
    volume: Uuid,
    pan: Uuid,
    width: Uuid,
}

/// One track with a volume envelope (default height), a pan one 100 px tall, a width one drawn over
/// the clips and a mute one hidden.
fn fx() -> Fx {
    let mut p = Project::new();
    p.set_fader_range(Some(fader_axis()));
    p.set_sample_rate(SR);
    p.set_tempo(120.0);
    let track = p.add_track("Vox", Uuid::nil());
    let volume = p.add_automation_lane(track, key::GAIN);
    let pan = p.add_automation_lane(track, key::PAN);
    p.set_automation_lane_height(pan, 100);
    let width = p.add_automation_lane(track, key::WIDTH);
    p.set_automation_lane_in_track(width, true);
    let mute = p.add_automation_lane(track, key::MUTED);
    p.set_automation_lane_shown(mute, false);
    Fx {
        p,
        track,
        volume,
        pan,
        width,
    }
}

#[test]
fn a_track_grows_by_its_bands_and_an_overlay_takes_no_room() {
    let f = fx();
    let mut rows = TrackRows::of(&f.p);
    let lane = rows.lanes(1.0, false)[0];
    let base = DEFAULT_TRACK_HEIGHT;
    assert_eq!(
        (lane.base, lane.height),
        (base, base + AUTO_LANE_HEIGHT_DEFAULT + 100),
        "the hidden mute and the overlaid width add nothing"
    );
    let bands = rows.envelope_bands(&lane, 1.0);
    let got: Vec<(Uuid, i32, i32, bool)> = bands
        .iter()
        .map(|b| (b.lane, b.top, b.height, b.overlay))
        .collect();
    assert_eq!(
        got,
        [
            (f.width, 0, base, true),
            (f.volume, base, AUTO_LANE_HEIGHT_DEFAULT, false),
            (f.pan, base + AUTO_LANE_HEIGHT_DEFAULT, 100, false),
        ],
        "overlays first, over the track's own lane; then the bands in the order they were added"
    );

    let zoomed = rows.lanes(2.0, false)[0];
    assert_eq!(
        zoomed.height - zoomed.base,
        2 * (AUTO_LANE_HEIGHT_DEFAULT + 100),
        "the bands zoom with the lanes: {zoomed:?}"
    );

    rows.show_envelopes = false;
    let gated = rows.lanes(1.0, false)[0];
    assert_eq!(gated.height, base, "View > Automation off: no room");
    assert!(rows.envelope_bands(&gated, 1.0).is_empty());
    assert_eq!(rows.tracks[0].id, f.track);
}

#[test]
fn a_band_draws_its_curve_on_the_played_axis_with_its_neutral_line_and_header() {
    let mut f = fx();
    let pt = |pos, value, curve| AutomationPoint {
        pos,
        value,
        curve,
        tension: 0.0,
    };
    f.p.set_automation_points(f.volume, vec![pt(0, 1.0, 0), pt(48000, 0.0, HOLD)]);
    f.p.set_automation_points(f.pan, vec![pt(0, -1.0, 0), pt(96000, 1.0, 0)]);
    f.p.set_automation_mode(f.pan, AutoMode::Latch);
    f.p.set_automation_enabled(f.width, false);
    f.p.set_automation_points(f.width, vec![pt(0, 1.0, 0)]);

    let mut v = ViewState::default();
    v.set_meter_map(f.p.meter_map());
    let mut a = Arrangement::default();
    a.refresh(&f.p, &v);
    a.set_size(&v, 400.0, 400.0);
    let (scene, headers) = a.envelopes(&f.p, &v);

    let names: Vec<&str> = headers.iter().map(|h| h.name.as_str()).collect();
    assert_eq!(names, ["Volume", "Pan"], "an overlay has no header block");
    assert_eq!(
        (headers[0].mode.as_str(), headers[1].mode.as_str()),
        ("", "LATCH"),
        "the mode only once it is past Read"
    );
    assert_eq!(display_name(&f.p, f.width), "Width");

    let by = |id| scene.envelopes.iter().find(|e| e.lane == id).unwrap();
    let (vol, pan, width) = (by(f.volume), by(f.pan), by(f.width));
    assert!(
        width.overlay && !width.in_force,
        "the width is drawn greyed over the clips"
    );

    // Unity on the fader's tapered axis, not halfway up a linear one.
    let h = f64::from(vol.height - 1.0);
    let unity_f = ((1.0 - fader_axis().to_normalised(1.0)) * h) as f32;
    let unity = unity_f.round();
    assert_eq!(
        (vol.neutral, vol.nodes[0].y),
        (unity, unity),
        "the volume's neutral line and its first point sit at unity: h {h}"
    );
    assert!(vol.nodes[1].hold, "a held segment's point is a square");
    assert!(
        vol.bends.len() == 1 && !vol.nodes[0].hold,
        "the ramp has a bend handle, the hold none: {:?}",
        vol.bends
    );
    // 120 BPM, 28 px a beat: one second is 56 px.
    assert_eq!(vol.nodes[1].x, 56.0);
    let at = |x: f32| vol.curve.iter().find(|p| p.0 == x).map(|p| p.1);
    assert_eq!(
        at(0.0),
        Some(unity_f + 0.5),
        "the curve starts at the first point's value, not rounded"
    );
    assert_eq!(
        at(100.0),
        Some(vol.height - 1.0 + 0.5),
        "past the last point it holds silence, at the bottom"
    );

    assert_eq!(
        pan.neutral,
        ((f64::from(pan.height - 1.0)) / 2.0).round() as f32,
        "a pan's neutral line is its centre"
    );
    assert_eq!(pan.height, 100.0);
}

#[test]
fn the_tempo_lane_holds_jumps_and_ramps_and_the_marker_lane_spans_its_regions() {
    use zonus_app_core::arrangement_lanes::y_for_bpm;
    let mut p = Project::new();
    p.set_sample_rate(SR);
    p.set_tempo(120.0);
    p.add_tempo_point(4.0, 140.0, false);
    p.add_tempo_point(8.0, 100.0, true);
    p.add_marker(0, "Intro", 0, 0);
    p.add_marker(24000, "Verse", 0, 48000);
    let mut v = ViewState::default();
    v.set_meter_map(p.meter_map());
    let mut a = Arrangement::default();
    a.refresh(&p, &v);
    a.set_size(&v, 800.0, 200.0);

    let h = 38.0;
    assert_eq!(y_for_bpm(240.0, h), 0.0, "the top is the fastest");
    assert_eq!(y_for_bpm(10.0, h), h - 1.0, "clamped at the bottom");
    let t = a.tempo_scene(&p, &v, h);
    // 28 px a beat: the jump at beat 4 is a riser at x 112, the ramp ends at beat 8, x 224.
    let (y120, y140, y100) = (
        y_for_bpm(120.0, h),
        y_for_bpm(140.0, h),
        y_for_bpm(100.0, h),
    );
    let riser = [(112.0, y120), (112.0, y140)];
    assert!(
        t.curve.windows(2).any(|w| w == riser),
        "held to the jump, then up: {:?}",
        t.curve
    );
    assert!(
        t.curve.contains(&(224.0, y100)),
        "a straight slope to the ramp's end"
    );
    let steps: Vec<bool> = t.dots.iter().map(|d| d.step).collect();
    assert_eq!(steps, [false, true, false], "only a jump is square");
    assert_eq!(t.dots[1].label, "140");

    let m = a.marker_scene(&p, &v);
    // Before the jump, at 120 BPM: 0.5 s is beat 1, 28 px; one second more is 56 px.
    let got: Vec<(f32, f32, bool, &str)> = m
        .marks
        .iter()
        .map(|k| (k.x0, k.x1, k.region, k.name.as_str()))
        .collect();
    assert_eq!(
        got,
        [(0.0, 0.0, false, "Intro"), (28.0, 84.0, true, "Verse")]
    );
}

mod editing {
    use super::*;
    use zonus_app_core::envelope_edit::{EnvelopeGesture, EnvelopeRelease};
    use zonus_app_core::point_lane::ClickMods;
    use zonus_model::automation_curve::BEND;

    /// Samples a second, as an integer.
    const S: i64 = 48000;

    fn arranged(f: &Fx) -> (Arrangement, ViewState) {
        let mut v = ViewState::default();
        v.set_meter_map(f.p.meter_map());
        let mut a = Arrangement::default();
        a.refresh(&f.p, &v);
        a.set_size(&v, 800.0, 400.0);
        (a, v)
    }

    fn shift() -> ClickMods {
        ClickMods {
            point_tool: true,
            ..Default::default()
        }
    }

    #[test]
    fn shift_adds_a_point_where_the_curve_already_is_and_takes_it_away_again() {
        let mut f = fx();
        let (a, mut v) = arranged(&f);
        // The volume band is y 84..142 under the 84 px lane.
        let band = a.envelope_band_at(&v, 100.0).expect("the volume band");
        assert_eq!((band.lane, band.top, band.height), (f.volume, 84, 58));
        let (g, edited) = EnvelopeGesture::press(&a, &mut f.p, &mut v, band, 100.0, 100.0, shift());
        assert!(g.is_none() && edited);
        let pts = f.p.automation_points(f.volume);
        // A new lane starts with a point at 0 holding the control's value. 100 px is beat 3.6,
        // snapped to beat 4 = 2 s; the value is the one in force there, unity.
        assert_eq!(pts.len(), 2);
        assert_eq!((pts[1].pos, pts[1].value), (2 * S, 1.0));
        let (a, mut v) = arranged(&f);
        // The point is drawn at x 112; ⇧ on it removes it.
        let scene = a.envelopes(&f.p, &v).0;
        let vol = scene.envelopes.iter().find(|e| e.lane == f.volume).unwrap();
        let y = vol.nodes[1].y + 84.0;
        let (_, edited) = EnvelopeGesture::press(&a, &mut f.p, &mut v, band, 112.0, y, shift());
        assert!(edited);
        assert_eq!(f.p.automation_points(f.volume).len(), 1);
    }

    #[test]
    fn a_point_drags_by_one_undo_step_and_a_handle_bends_its_segment() {
        let mut f = fx();
        let pt = |pos, value| AutomationPoint {
            pos,
            value,
            curve: 0,
            tension: 0.0,
        };
        f.p.set_automation_points(f.pan, vec![pt(0, -1.0), pt(2 * S, 1.0)]);
        f.p.graph_mut().clear_history();
        let (a, mut v) = arranged(&f);
        let band = a.envelope_band_at(&v, 150.0).expect("the pan band");
        assert_eq!((band.lane, band.top, band.height), (f.pan, 142, 100));
        // The second point is at x 112, at the band's top (+1).
        let (g, _) = EnvelopeGesture::press(
            &a,
            &mut f.p,
            &mut v,
            band,
            112.0,
            142.0,
            ClickMods::default(),
        );
        let mut g = g.expect("a drag");
        assert!(
            v.is_automation_point_selected(f.pan, 1),
            "the press selects it"
        );
        // Down to the centre line: snapped onto it (0) within 5 px.
        g.drag_to(&a, &f.p, &mut v, 112.0, 142.0 + 47.0, false);
        assert_eq!(g.release(&a, &mut f.p, &v), EnvelopeRelease::Edited);
        assert_eq!(f.p.automation_points(f.pan)[1].value, 0.0);
        f.p.undo();
        assert_eq!(f.p.automation_points(f.pan)[1].value, 1.0, "one undo");

        // The rising segment's handle at its middle (x 56, y on the curve there): up bends it up.
        let (a, mut v) = arranged(&f);
        let mid_y = 142.0 + 49.5;
        let (g, _) = EnvelopeGesture::press(
            &a,
            &mut f.p,
            &mut v,
            band,
            56.0,
            mid_y,
            ClickMods::default(),
        );
        let mut g = g.expect("a bend");
        g.drag_to(&a, &f.p, &mut v, 56.0, mid_y - 2.0, false);
        assert_eq!(
            g.clone().release(&a, &mut f.p, &v),
            EnvelopeRelease::Nothing,
            "under the threshold the shape is untouched"
        );
        g.drag_to(&a, &f.p, &mut v, 56.0, mid_y - 28.0, false);
        assert_eq!(g.release(&a, &mut f.p, &v), EnvelopeRelease::Edited);
        let p0 = f.p.automation_points(f.pan)[0];
        assert_eq!(p0.curve, BEND);
        assert!(
            p0.tension > 0.4,
            "up raises a rising segment: {}",
            p0.tension
        );
    }

    #[test]
    fn a_rubber_band_selects_the_points_it_encloses_and_a_click_locates() {
        let mut f = fx();
        let pt = |pos, value| AutomationPoint {
            pos,
            value,
            curve: 0,
            tension: 0.0,
        };
        f.p.set_automation_points(f.pan, vec![pt(S, 0.0), pt(2 * S, 0.0), pt(4 * S, 0.0)]);
        let (a, mut v) = arranged(&f);
        let band = a.envelope_band_at(&v, 150.0).unwrap();
        let (g, _) = EnvelopeGesture::press(
            &a,
            &mut f.p,
            &mut v,
            band,
            40.0,
            150.0,
            ClickMods::default(),
        );
        let mut g = g.expect("a rubber band");
        g.drag_to(&a, &f.p, &mut v, 150.0, 230.0, false);
        assert_eq!(
            v.selected_automation_points(),
            [0, 1],
            "the first two, at x 56 and 112"
        );
        assert_eq!(g.release(&a, &mut f.p, &v), EnvelopeRelease::Nothing);
        let (g, _) = EnvelopeGesture::press(
            &a,
            &mut f.p,
            &mut v,
            band,
            168.0,
            150.0,
            ClickMods::default(),
        );
        assert_eq!(
            g.unwrap().release(&a, &mut f.p, &v),
            EnvelopeRelease::Locate(3 * S),
            "a click there locates, on the grid"
        );
    }
}

mod resizing {
    use super::*;
    use zonus_app_core::lane_resize::{self, Grip, LaneResize};

    #[test]
    fn the_grips_resize_a_track_and_an_envelope_band_and_a_double_click_resets() {
        let mut f = fx();
        let mut v = ViewState::default();
        v.set_meter_map(f.p.meter_map());
        let mut a = Arrangement::default();
        a.refresh(&f.p, &v);
        a.set_size(&v, 800.0, 400.0);
        // The track's own region ends at 84 (its envelopes below are theirs); the volume band ends
        // at 142.
        assert_eq!(a.grip_at(&v, 82.0), Some(Grip::Track(f.track)));
        assert_eq!(a.grip_at(&v, 140.0), Some(Grip::Envelope(f.volume)));
        assert_eq!(a.grip_at(&v, 60.0), None);
        let r = LaneResize::press(&a, &f.p, Grip::Track(f.track), 82.0);
        r.drag_to(&a, &mut f.p, &v, 102.0);
        a.refresh(&f.p, &v);
        assert_eq!(a.lanes()[0].base, DEFAULT_TRACK_HEIGHT + 20);
        let r = LaneResize::press(&a, &f.p, Grip::Envelope(f.volume), 160.0);
        r.drag_to(&a, &mut f.p, &v, 400.0);
        assert_eq!(f.p.automation_lane_height(f.volume), 298, "58 + 240");
        r.drag_to(&a, &mut f.p, &v, -400.0);
        assert_eq!(
            f.p.automation_lane_height(f.volume),
            28,
            "clamped to the minimum"
        );
        lane_resize::reset(&mut f.p, Grip::Envelope(f.volume));
        assert_eq!(f.p.automation_lane_height(f.volume), 0, "the default again");
        lane_resize::reset(&mut f.p, Grip::Track(f.track));
        a.refresh(&f.p, &v);
        assert_eq!(a.lanes()[0].base, DEFAULT_TRACK_HEIGHT);
    }
}

mod menus {
    use super::*;
    use zonus_app_core::envelope_menu::{self as em, EnvelopeMenuKind as K};
    use zonus_model::automation_curve::{BEND, SMOOTH};

    const S: i64 = 48000;

    #[test]
    fn a_right_click_names_a_point_a_segment_or_the_lane_and_each_menu_acts() {
        let mut f = fx();
        let pt = |pos, value| AutomationPoint {
            pos,
            value,
            curve: 0,
            tension: 0.0,
        };
        f.p.set_automation_points(f.pan, vec![pt(0, -1.0), pt(2 * S, 1.0), pt(4 * S, 0.0)]);
        let mut v = ViewState::default();
        v.set_meter_map(f.p.meter_map());
        let mut a = Arrangement::default();
        a.refresh(&f.p, &v);
        a.set_size(&v, 800.0, 400.0);
        let band = a.envelope_band_at(&v, 150.0).unwrap();
        // The second point is at x 112, at the band's top; between it and the third, a segment.
        assert_eq!(
            a.envelope_menu_at(&f.p, &mut v, band, 112.0, 142.0),
            K::Point(1)
        );
        assert!(v.is_automation_point_selected(f.pan, 1), "selected first");
        assert_eq!(
            a.envelope_menu_at(&f.p, &mut v, band, 150.0, 230.0),
            K::Segment(1)
        );
        assert_eq!(
            a.envelope_menu_at(&f.p, &mut v, band, 400.0, 230.0),
            K::Lane
        );

        // A segment smoothed, then every segment like it.
        assert!(em::perform(
            &mut f.p,
            &mut v,
            f.pan,
            K::Segment(1),
            em::SHAPE + 1
        ));
        assert_eq!(f.p.automation_points(f.pan)[1].curve, SMOOTH);
        assert!(em::perform(
            &mut f.p,
            &mut v,
            f.pan,
            K::Segment(1),
            em::APPLY_TO_ALL
        ));
        assert!(
            f.p.automation_points(f.pan)
                .iter()
                .all(|p| p.curve == SMOOTH)
        );
        // "Fast at the start" is a bend upward, ticked in the point's menu.
        em::perform(&mut f.p, &mut v, f.pan, K::Point(0), em::SHAPE + 2);
        let p0 = f.p.automation_points(f.pan)[0];
        assert_eq!((p0.curve, p0.tension), (BEND, 0.5));
        let rows = em::envelope_menu(&f.p, &v, f.pan, K::Point(0));
        assert!(rows.contains(&zonus_app_core::menu_rows::MenuRow::Item {
            id: em::SHAPE + 2,
            label: "Fast at the start".into(),
            enabled: true,
            checked: Some(true),
            decor: None,
        }));
        // Set Value: the field beside the point, holding its value; a number typed lands clamped
        // to the target's range, anything else changes nothing.
        let (rect, text) = a.envelope_value_field(&f.p, &v, f.pan, 1).unwrap();
        assert_eq!(
            (rect.0, rect.2, rect.3, text.as_str()),
            (120.0, 64.0, 18.0, "1")
        );
        assert!(em::set_typed_value(&mut f.p, f.pan, 1, 2 * S, "0.25"));
        assert_eq!(f.p.automation_points(f.pan)[1].value, 0.25);
        assert!(em::set_typed_value(&mut f.p, f.pan, 1, 2 * S, "7"));
        assert_eq!(f.p.automation_points(f.pan)[1].value, 1.0, "clamped");
        assert!(!em::set_typed_value(&mut f.p, f.pan, 1, 2 * S, "left"));
        assert!(
            !em::set_typed_value(&mut f.p, f.pan, 1, 3 * S, "0"),
            "no point there any more"
        );
        // The lane's: select all, delete them, the height, the header block's own items.
        em::perform(&mut f.p, &mut v, f.pan, K::Lane, em::SELECT_ALL);
        assert_eq!(v.selected_automation_points(), [0, 1, 2]);
        em::perform(&mut f.p, &mut v, f.pan, K::Lane, em::DELETE_SELECTED);
        assert!(f.p.automation_points(f.pan).is_empty());
        em::perform(&mut f.p, &mut v, f.pan, K::Lane, em::HEIGHT + 2);
        assert_eq!(f.p.automation_lane_height(f.pan), 110);
        em::perform(
            &mut f.p,
            &mut v,
            f.pan,
            K::Lane,
            zonus_app_core::header_menu::LANE_BYPASS,
        );
        assert!(
            !f.p.is_automation_enabled(f.pan),
            "the header block's items work here too"
        );
    }
}

/// An envelope drawn over the clips (C++ `AutomationLane::hitTest`, `labelBounds`): it claims only
/// its points, its handles and 4 px either side of its line -- the clip under it keeps the rest --
/// and it is named on a plate pinned down the lane's left edge, one per overlay.
mod overlays {
    use super::*;
    use zonus_app_core::envelope_edit::EnvelopeGesture;
    use zonus_app_core::point_lane::ClickMods;

    const S: i64 = 48000;

    #[test]
    fn an_overlay_is_hit_on_its_line_and_named_on_a_stacked_plate() {
        let mut f = fx();
        let pt = |pos, value| AutomationPoint {
            pos,
            value,
            curve: 0,
            tension: 0.0,
        };
        f.p.set_automation_points(f.width, vec![pt(0, 0.0), pt(4 * S, 2.0)]);
        f.p.set_automation_lane_in_track(f.pan, true);
        f.p.set_automation_mode(f.pan, AutoMode::Latch);
        let mut v = ViewState::default();
        v.set_meter_map(f.p.meter_map());
        let mut a = Arrangement::default();
        a.refresh(&f.p, &v);
        a.set_size(&v, 800.0, 400.0);

        let scene = a.envelopes(&f.p, &v).0;
        let width = scene.envelopes.iter().find(|e| e.lane == f.width).unwrap();
        let pan = scene.envelopes.iter().find(|e| e.lane == f.pan).unwrap();
        // The line's height at x 200, on the 84 px track lane.
        let (_, line) = *width.curve.iter().find(|(x, _)| *x == 200.0).unwrap();
        let on = a.envelope_overlay_at(&f.p, &v, 200.0, line + 2.0);
        assert_eq!(
            on.map(|b| b.lane),
            Some(f.width),
            "within 4 px of the line, at y {line}"
        );
        let off = if line > 42.0 {
            line - 20.0
        } else {
            line + 20.0
        };
        assert_eq!(
            a.envelope_overlay_at(&f.p, &v, 200.0, off).map(|b| b.lane),
            None,
            "20 px away the clip under it is asked (line {line}, y {off})"
        );
        assert_eq!(
            a.envelope_at(&f.p, &v, 200.0, 100.0).map(|b| b.lane),
            Some(f.volume),
            "a band under the lane is found as before"
        );

        let label = |e: &zonus_app_core::arrangement_envelopes::Envelope| {
            let l = e.label.clone().expect("an overlay has a plate");
            (l.y, l.height, l.name, l.state, l.loud)
        };
        // Stacked in the order the lanes were added: pan, then width.
        assert_eq!(
            label(pan),
            (2.0, 16.0, "Pan".to_string(), "(Latch)".to_string(), true),
            "the first overlay's plate at the top; an armed mode in the record colour"
        );
        assert_eq!(
            label(width),
            (20.0, 16.0, "Width".to_string(), "(Read)".to_string(), false),
            "the second stacked under it, its mode in brackets, Read included"
        );
        let vol = scene.envelopes.iter().find(|e| e.lane == f.volume).unwrap();
        assert!(vol.label.is_none(), "a band has its header block instead");

        // A press on the overlay's line edits the envelope: ⇧ adds a point there.
        let band = on.unwrap();
        let shift = ClickMods {
            point_tool: true,
            ..Default::default()
        };
        let before = f.p.automation_points(f.width).len();
        let (g, edited) = EnvelopeGesture::press(&a, &mut f.p, &mut v, band, 200.0, line, shift);
        assert!(g.is_none() && edited);
        assert_eq!(
            f.p.automation_points(f.width).len(),
            before + 1,
            "a point added"
        );
    }
}

/// Why a drawn envelope may not be heard (C++ `isAutomationBakedIn`, `isAutomationUnrouted`,
/// `paintAutomationHeaders`): a lane inside a frozen track's chain says FROZEN and is greyed while
/// its volume, downstream of the capture, stays in force; a controller with no MIDI destination
/// says NO MIDI OUT; both quietly, unlike an armed mode; a plate says the same in brackets.
mod states {
    use super::*;
    use zonus_model::project::{DeviceRuntime, PathPoint, RunningState};

    /// A runtime that runs nothing: every chain is empty of MIDI.
    #[derive(Debug)]
    struct NoDevices;

    impl DeviceRuntime for NoDevices {
        fn running_state(&self, _: &zonus_box::BoxData) -> Option<RunningState> {
            None
        }
        fn whole_state(&self, _: &zonus_box::BoxData) -> Option<RunningState> {
            None
        }
    }

    #[test]
    fn frozen_and_unrouted_lanes_say_why_they_are_not_heard() {
        let mut f = fx();
        f.p.set_device_runtime(Some(Box::new(NoDevices)));
        let tree =
            f.p.add_fx_tree(f.track, PathPoint::PrePan, PathPoint::PostFader, 1.0);
        let ret = f.p.add_automation_lane(tree, key::WET);
        let cc =
            f.p.add_automation_lane(f.track, &zonus_model::automation_target::cc_key(74));
        assert!(!ret.is_nil() && !cc.is_nil());
        let mut v = ViewState::default();
        v.set_meter_map(f.p.meter_map());
        let scene = |p: &Project, v: &ViewState| {
            let mut a = Arrangement::default();
            a.refresh(p, v);
            a.set_size(v, 800.0, 2000.0);
            a.envelopes(p, v)
        };

        let (_, blocks) = scene(&f.p, &v);
        let block = |b: &[zonus_app_core::arrangement_envelopes::EnvelopeHeader], name: &str| {
            let h = b.iter().find(|h| h.name == name).unwrap_or_else(|| {
                panic!(
                    "{name} not in {:?}",
                    b.iter().map(|h| &h.name).collect::<Vec<_>>()
                )
            });
            (h.on, h.mode.clone(), h.quiet)
        };
        assert_eq!(
            block(&blocks, "CC 74  Brightness"),
            (false, "NO MIDI OUT".to_string(), true),
            "a controller with nowhere to go"
        );
        assert_eq!(block(&blocks, "FX Return"), (true, String::new(), false));

        f.p.graph_mut()
            .set_view_property(f.track, key::FROZEN, true);
        let (envs, blocks) = scene(&f.p, &v);
        assert_eq!(
            block(&blocks, "FX Return"),
            (false, "FROZEN".to_string(), true),
            "inside the frozen chain: baked into the capture"
        );
        assert_eq!(
            block(&blocks, "Volume"),
            (true, String::new(), false),
            "the fader is downstream of the capture: still in force"
        );
        let ret_env = envs.envelopes.iter().find(|e| e.lane == ret).unwrap();
        assert!(!ret_env.in_force, "its curve greyed");

        // Over the clips, the plate says it in brackets.
        f.p.set_automation_lane_in_track(ret, true);
        let (envs, _) = scene(&f.p, &v);
        let plate = (envs.envelopes.iter())
            .find(|e| e.lane == ret)
            .and_then(|e| e.label.clone())
            .unwrap();
        assert_eq!(
            (plate.state.as_str(), plate.loud, plate.on),
            ("(frozen)", false, true),
            "frozen, quietly; the name still reads as switched on"
        );
    }
}

/// C++ `getAutomationDisplayName`: a device's lanes are named by the device -- a built-in one,
/// whose box carries no name, by its running processor -- and a parameter by the running device's
/// own name for it ("Ratio", not `ratio`); the bare id while the device has no such parameter.
mod device_lane_names {
    use super::*;
    use zonus_model::project::{DeviceRuntime, ProcessorFacts, RunningState};

    /// Devices running as "Compressor", calling their "ratio" "Ratio".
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
            (id == "ratio").then(|| "Ratio".to_string())
        }
        fn processor(&self, _: &zonus_box::BoxData) -> Option<ProcessorFacts> {
            Some(ProcessorFacts {
                name: "Compressor".into(),
                ..Default::default()
            })
        }
    }

    #[test]
    fn a_devices_lanes_are_named_by_the_running_device() {
        let mut p = crate::fx_fixture::project();
        p.set_device_runtime(Some(Box::new(Named)));
        let t = p.add_track("Vox", Uuid::nil());
        let comp = p.add_effect(t, "compressor");
        assert!(!comp.is_nil());
        let mix = p.add_automation_lane(comp, key::MIX);
        let ratio = p.add_automation_lane(comp, &format!("{}ratio", key::PARAM_PREFIX));
        let gone = p.add_automation_lane(comp, &format!("{}gone", key::PARAM_PREFIX));
        assert_eq!(display_name(&p, mix), "Compressor Mix", "not a bare Mix");
        assert_eq!(display_name(&p, ratio), "Compressor \u{b7} Ratio");
        assert!(
            !gone.is_nil(),
            "a lane for a key the device does not answer"
        );
        assert_eq!(display_name(&p, gone), "gone", "no such parameter: its id");
    }
}
