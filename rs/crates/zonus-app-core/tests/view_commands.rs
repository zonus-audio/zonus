//! The View toggles (C++ `MainComponent::perform` and their ticks) and the arrangement following
//! the playhead (`ArrangementPanel::followPlayhead`, `scrollToPlayhead`).

use zonus_app_core::arrangement::Arrangement;
use zonus_app_core::commands;
use zonus_app_core::playhead_follow::{PlayheadFollow, scroll_to_playhead};
use zonus_app_core::ui_settings::UiSettings;
use zonus_app_core::view_commands::{self as vc, ViewOutcome};
use zonus_app_core::view_state::ViewState;
use zonus_box::Uuid;
use zonus_model::project::Project;

#[test]
fn each_toggle_flips_where_cpp_keeps_it_and_ticks_say_so() {
    let mut p = Project::new();
    p.ensure_master_track();
    let mut v = ViewState::default();
    let mut st = UiSettings::default();
    vc::view_from_settings(&st, &mut v);
    let cases = [
        (commands::AUTOSCROLL, ViewOutcome::Tick),
        (commands::TOGGLE_SNAP, ViewOutcome::Tick),
        (commands::SHOW_MARKERS, ViewOutcome::Strips),
        (commands::SHOW_AUTOMATION, ViewOutcome::Arrangement),
        (commands::MONO_WAVEFORM, ViewOutcome::Arrangement),
        (commands::GRID_OVER_CLIPS, ViewOutcome::Arrangement),
        (commands::TOGGLE_MASTER_LANE, ViewOutcome::Arrangement),
    ];
    for (id, outcome) in cases {
        let before = vc::ticked(id, &st, &v, &p).unwrap();
        assert_eq!(vc::perform(id, &mut st, &mut v, &mut p), Some(outcome));
        assert_eq!(vc::ticked(id, &st, &v, &p), Some(!before), "{id:?} flipped");
    }
    assert_eq!(
        st.snap_enabled,
        v.is_snap_enabled(),
        "snap kept in the settings too"
    );
    assert_eq!(
        p.view_waveform_mono(),
        v.is_waveform_mono(),
        "mono kept with the project"
    );
    assert_eq!(st.grid_over_clips, v.is_grid_over_clips());
    assert_eq!(vc::perform(commands::UNDO, &mut st, &mut v, &mut p), None);
    assert!(!p.graph().can_undo(), "a view toggle is no undo step");
}

fn arrangement() -> (Arrangement, ViewState) {
    // A comp a few minutes long, so the timeline is wider than the view.
    let mut p = Project::new();
    p.set_sample_rate(48000.0);
    let t = p.add_track("A", Uuid::nil());
    p.add_comp_group(t, 0, 200 * 48000);
    let v = ViewState::default();
    let mut a = Arrangement::default();
    a.refresh(&p, &v);
    a.set_size(&v, 1000.0, 400.0);
    (a, v)
}

#[test]
fn smooth_follow_holds_the_playhead_at_40_percent_and_lets_go_when_scrolled_away() {
    let now = std::time::Instant::now();
    let (mut a, v) = arrangement();
    let mut f = PlayheadFollow::default();
    let room = a.content_width(&v) - a.width;
    assert!(room > 2000.0, "room to scroll: {room}");
    f.step(&mut a, &v, 300.0, false, now);
    assert_eq!(a.scroll_x, 0.0, "short of the line: still");
    f.step(&mut a, &v, 700.0, false, now);
    assert_eq!(a.scroll_x, 300.0, "past it: the playhead at 400 px in");
    // Scrolled away by hand: the follow lets go while the playhead is off screen...
    a.scroll_to(&v, 2000.0, 0.0);
    f.step(&mut a, &v, 800.0, false, now);
    assert_eq!(a.scroll_x, 2000.0, "left where it was put");
    // ...and takes it up again once the playhead is back on screen.
    f.step(&mut a, &v, 2500.0, false, now);
    f.step(&mut a, &v, 2900.0, false, now);
    assert_eq!(a.scroll_x, 2500.0);
}

#[test]
fn smooth_follow_scrolls_in_whole_pixels_whatever_the_playhead() {
    // A fractional scroll blends each 1 px waveform column across two pixels, and the waveforms
    // pulse brighter and dimmer while the view follows.
    let (mut a, v) = arrangement();
    let mut f = PlayheadFollow::default();
    let now = std::time::Instant::now();
    for px in [700.25, 700.5, 701.75, 1234.999, 1500.01] {
        f.step(&mut a, &v, px, false, now);
        assert_eq!(
            a.scroll_x,
            (px - 400.0_f64).floor(),
            "playhead at {px}: scroll {}",
            a.scroll_x
        );
    }
}

#[test]
fn page_follow_jumps_a_page_and_scroll_to_playhead_centres() {
    let (mut a, v) = arrangement();
    let mut f = PlayheadFollow::default();
    let now = std::time::Instant::now();
    f.step(&mut a, &v, 990.0, true, now);
    assert_eq!(a.scroll_x, 0.0, "still on the page");
    f.step(&mut a, &v, 997.0, true, now);
    assert_eq!(a.scroll_x, 897.0, "off it: a tenth in");
    scroll_to_playhead(&mut a, &v, 3000.0);
    assert_eq!(a.scroll_x, 2500.0, "centred");
}

#[test]
fn taller_and_shorter_envelope_lanes_step_the_selected_tracks_lanes_and_are_not_undone() {
    use zonus_model::schema::key;
    let mut p = Project::new();
    let (a, b) = (p.add_track("A", Uuid::nil()), p.add_track("B", Uuid::nil()));
    let lanes = [
        p.add_automation_lane(a, key::GAIN),
        p.add_automation_lane(a, key::PAN),
        p.add_automation_lane(b, key::GAIN),
    ];
    p.graph_mut().clear_history();
    let (mut st, mut v) = (UiSettings::default(), ViewState::default());
    let heights = |p: &Project| lanes.map(|l| p.automation_lane_height(l));
    let before = heights(&p);
    v.select_track(Some(a));
    let taller = commands::AUTOMATION_LANES_TALLER;
    assert_eq!(
        vc::perform(taller, &mut st, &mut v, &mut p),
        Some(ViewOutcome::Arrangement)
    );
    let h = heights(&p);
    let step = vc::LANE_STEP;
    let default = zonus_app_core::track_layout::AUTO_LANE_HEIGHT_DEFAULT;
    assert_eq!(
        h,
        [default + step, default + step, before[2]],
        "{before:?} -> {h:?}"
    );
    p.undo();
    assert_eq!(heights(&p), h, "a view property, as C++: no undo step");
    v.select_track(None);
    vc::perform(commands::AUTOMATION_LANES_SHORTER, &mut st, &mut v, &mut p);
    assert_eq!(
        heights(&p),
        [default, default, default - step],
        "nothing selected: every track's"
    );
}

#[test]
fn snap_targets_magnetic_snap_and_the_resolution_are_view_commands() {
    use zonus_app_core::snap_grid::SnapGrid;
    let mut p = Project::new();
    let (mut st, mut v) = (UiSettings::default(), ViewState::default());
    let tick = |id, st: &UiSettings, v: &ViewState, p: &Project| vc::ticked(id, st, v, p);
    let grid = v.snap_to_grid();
    vc::perform(commands::SNAP_TARGET_GRID, &mut st, &mut v, &mut p);
    assert_eq!(v.snap_to_grid(), !grid, "toggled");
    assert_eq!(st.snap_to_grid, !grid, "and kept for ui.json");
    assert_eq!(tick(commands::SNAP_TARGET_GRID, &st, &v, &p), Some(!grid));
    let markers = v.snap_to_markers();
    vc::perform(commands::SNAP_TARGET_MARKERS, &mut st, &mut v, &mut p);
    assert_eq!(
        (v.snap_to_markers(), v.snap_to_grid()),
        (!markers, !grid),
        "one at a time"
    );

    let magnetic = v.is_magnetic_snap();
    vc::perform(commands::TOGGLE_MAGNETIC_SNAP, &mut st, &mut v, &mut p);
    assert_eq!(
        (v.is_magnetic_snap(), st.magnetic_snap),
        (!magnetic, !magnetic)
    );

    v.set_snap_grid(SnapGrid::Div16T);
    assert_eq!(
        vc::perform(commands::CYCLE_SNAP_RESOLUTION, &mut st, &mut v, &mut p),
        Some(ViewOutcome::Arrangement)
    );
    assert_eq!(v.snap_grid(), SnapGrid::Bar, "wraps to the first");
    assert_eq!(st.snap_grid, SnapGrid::Bar.to_int());
}
