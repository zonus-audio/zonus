//! Editing the tempo lane (C++ `TempoLane`'s mouse): ⇧ adds and removes points (never the start
//! anchor), a point drags with its selection, empty space boxes or locates -- and a point sits on
//! the GRID's beat, which a bar alignment shifts from the beat it is stored at.

use zonus_app_core::arrangement::Arrangement;
use zonus_app_core::arrangement_lanes::y_for_bpm;
use zonus_app_core::point_lane::ClickMods;
use zonus_app_core::tempo_edit::{TempoGesture, TempoRelease, bpm_for_y};
use zonus_app_core::view_state::ViewState;
use zonus_model::project::Project;

const SR: i64 = 48000;
/// The tempo lane's height.
const H: f32 = 38.0;

fn fx() -> (Project, ViewState, Arrangement) {
    let mut p = Project::new();
    p.set_sample_rate(SR as f64);
    p.set_tempo(120.0);
    p.graph_mut().clear_history();
    let mut v = ViewState::default();
    v.set_meter_map(p.meter_map());
    let mut a = Arrangement::default();
    a.refresh(&p, &v);
    a.set_size(&v, 800.0, 400.0);
    (p, v, a)
}

fn shift() -> ClickMods {
    ClickMods {
        point_tool: true,
        ..Default::default()
    }
}

#[test]
fn shift_adds_a_point_at_the_tempo_in_force_and_the_anchor_cannot_go() {
    let (mut p, mut v, a) = fx();
    // 120 BPM sits at y 22 of a 38 px lane; 100 px is beat 3.6, snapped to 4 (x 112).
    assert_eq!(y_for_bpm(120.0, H), 22.0);
    let (g, edited) = TempoGesture::press(&a, &mut p, &mut v, 100.0, 5.0, H, shift());
    assert!(g.is_none() && edited);
    let pts = p.tempo_map().points().to_vec();
    assert_eq!(pts.len(), 2);
    assert_eq!(
        (pts[1].beat, pts[1].bpm),
        (4.0, 120.0),
        "the curve does not bend by being placed"
    );
    let (_, edited) = TempoGesture::press(&a, &mut p, &mut v, 0.0, 22.0, H, shift());
    assert!(!edited, "the start anchor is not offered");
    let (_, edited) = TempoGesture::press(&a, &mut p, &mut v, 112.0, 22.0, H, shift());
    assert!(edited);
    assert_eq!(p.tempo_map().points().len(), 1, "⇧ on a point removes it");
}

#[test]
fn a_point_drags_its_tempo_by_one_undo_step_and_a_click_locates() {
    let (mut p, mut v, a) = fx();
    p.add_tempo_point(4.0, 120.0, false);
    p.graph_mut().clear_history();
    let (g, _) = TempoGesture::press(&a, &mut p, &mut v, 112.0, 22.0, H, ClickMods::default());
    let mut g = g.expect("a drag");
    assert!(v.is_tempo_point_selected(1));
    g.drag_to(&a, &p, &mut v, 112.0, 3.0, H, false);
    assert_eq!(g.release(&a, &mut p, &v, false), TempoRelease::Edited);
    let pt = p.tempo_map().points()[1];
    assert_eq!(
        (pt.beat, pt.bpm),
        (4.0, bpm_for_y(3, H)),
        "up is faster, the beat on the grid"
    );
    p.undo();
    assert_eq!(p.tempo_map().points()[1].bpm, 120.0, "one undo");
    let (g, _) = TempoGesture::press(&a, &mut p, &mut v, 170.0, 30.0, H, ClickMods::default());
    assert_eq!(
        g.unwrap().release(&a, &mut p, &v, false),
        TempoRelease::Locate(3 * SR),
        "170 px is beat 6.1, on the beat grid 6 = 3 s"
    );
}

#[test]
fn a_point_is_drawn_and_grabbed_on_the_grids_beat() {
    let (mut p, v, mut a) = fx();
    p.add_tempo_point(4.0, 120.0, false);
    // Bars aligned a beat later: the grid runs one beat ahead of the stored beats.
    p.set_grid_beat_offset(1.0);
    a.refresh(&p, &v);
    let s = a.tempo_scene(&p, &v, H);
    assert_eq!(s.dots[1].x, 140.0, "stored beat 4 is grid beat 5, x 140");
    assert_eq!(a.tempo_point_at(&p, &v, 140.0, 22.0, H), Some(1));
    assert_eq!(a.tempo_point_at(&p, &v, 112.0, 22.0, H), None);
}

#[test]
fn a_plain_click_on_a_points_bpm_types_it_and_a_command_click_does_not() {
    let (mut p, mut v, a) = fx();
    // The anchor's label: 6 px right of it; 120 BPM sits at y 22, below the lane's middle, so the
    // label goes above the point, at y 4.
    let (lx, ly, lw, lh) = a.tempo_label_rect(&p, &v, 0, H).expect("its label");
    assert_eq!((lx, ly, lw, lh), (6.0, 4.0, 36.0, 12.0));
    assert_eq!(a.tempo_label_at(&p, &v, 20.0, 8.0, H), Some(0));
    let (g, _) = TempoGesture::press(&a, &mut p, &mut v, 20.0, 8.0, H, ClickMods::default());
    assert_eq!(
        g.unwrap().release(&a, &mut p, &v, false),
        TempoRelease::EditBpm(0)
    );
    let cmd = ClickMods {
        select_toggle: true,
        free_place: true,
        ..Default::default()
    };
    let (g, _) = TempoGesture::press(&a, &mut p, &mut v, 20.0, 8.0, H, cmd);
    assert!(
        matches!(
            g.unwrap().release(&a, &mut p, &v, true),
            TempoRelease::Locate(_)
        ),
        "⌘ is not a plain click"
    );
}

#[test]
fn a_tempo_points_editor_shows_and_sets_its_position_bpm_and_kind() {
    use zonus_app_core::tempo_point_edit as tpe;
    let mut p = zonus_model::project::Project::new();
    p.set_sample_rate(48000.0);
    p.set_tempo(120.0);
    p.add_tempo_point(8.0, 140.0, true);
    let first = tpe::form(&p, 0).unwrap();
    assert_eq!(
        (first.position, first.bpm.as_str(), first.jump),
        (None, "120.00", false),
        "the anchor shows no position"
    );
    let second = tpe::form(&p, 1).unwrap();
    assert_eq!(
        second.position.as_deref(),
        Some("3:1:0"),
        "beat 8 is bar 3 in 4/4"
    );
    assert!(!second.jump, "a ramp into it");
    assert!(tpe::form(&p, 2).is_none());

    assert_eq!(tpe::parse_position("5:2:480"), (5, 2, 480));
    assert_eq!(
        tpe::parse_position("4::2"),
        (4, 1, 2),
        "an empty part is 0, clamped"
    );
    assert_eq!(tpe::parse_position("7"), (7, 1, 0));
    assert_eq!(tpe::parse_position("0:0:9999"), (1, 1, 959));

    // Bar 5, beat 2 and a half: beat 17.5.
    assert!(tpe::apply(&mut p, 1, Some("5:2:480"), "96.5", true));
    let pt = p.tempo_map().points()[1];
    assert_eq!((pt.beat, pt.bpm, pt.ramp), (17.5, 96.5, false));
    assert!(
        !tpe::apply(&mut p, 1, None, "abc", false),
        "no BPM: nothing"
    );
    assert!(!tpe::apply(&mut p, 1, None, "0", false));
    // The anchor keeps its place whatever is typed.
    assert!(tpe::apply(&mut p, 0, Some("9:1:0"), "100", false));
    assert_eq!(p.tempo_map().points()[0].beat, 0.0);
    assert_eq!(p.tempo_map().points()[0].bpm, 100.0);
}

#[test]
fn the_tempo_map_table_lists_the_points_and_its_verbs_follow_the_selection() {
    use zonus_app_core::tempo_table::{self as tt, TableVerb};
    let mut p = zonus_model::project::Project::new();
    p.set_sample_rate(48000.0);
    p.set_tempo(120.0);
    p.add_tempo_point(8.0, 140.0, false);
    assert_eq!(
        tt::rows(&p),
        [
            ["1", "1:1:0", "120.00", "Ramp", ""].map(String::from),
            ["2", "3:1:0", "140.00", "Jump", "\u{d7}"].map(String::from),
        ],
        "the start anchor has no ×"
    );
    let mut v = zonus_app_core::view_state::ViewState::default();
    let on = |v: &zonus_app_core::view_state::ViewState| {
        [
            TableVerb::Delete,
            TableVerb::Average,
            TableVerb::Merge,
            TableVerb::Snap,
            TableVerb::Add,
        ]
        .map(|verb| tt::enabled(v, verb))
    };
    assert_eq!(
        on(&v),
        [false, false, false, false, true],
        "nothing selected"
    );
    v.select_tempo_points(vec![0]);
    assert_eq!(
        on(&v),
        [false, false, false, false, true],
        "the anchor alone"
    );
    v.select_tempo_points(vec![0, 1]);
    assert_eq!(on(&v), [true, true, true, true, true]);

    assert!(tt::perform(&mut p, &mut v, TableVerb::Average));
    let bpms: Vec<f64> = p.tempo_map().points().iter().map(|q| q.bpm).collect();
    assert_eq!(bpms, [130.0, 130.0], "averaged");
    assert!(tt::perform(&mut p, &mut v, TableVerb::Add));
    let last = *p.tempo_map().points().last().unwrap();
    assert_eq!(
        (last.beat, last.bpm, last.ramp),
        (12.0, 130.0, true),
        "a bar past the last"
    );
    v.select_tempo_points(vec![2]);
    assert!(tt::perform(&mut p, &mut v, TableVerb::Delete));
    assert_eq!(p.tempo_map().points().len(), 2);
}
