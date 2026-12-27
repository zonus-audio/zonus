//! What each gesture snaps to (C++ `snapSample`, `timelineSampleForX`): a take's edit and a file
//! drop take the stopped playhead among their targets, the tempo lane's click takes the grid only,
//! and a comp swipe takes the raw position. Each lands where the number says, not where the grid is.

use zonus_app_core::clip_hit::PlayheadSnap;
use zonus_app_core::clip_swipe::TakeSwipe;
use zonus_app_core::file_drop::DropTarget;
use zonus_app_core::point_lane::ClickMods;
use zonus_app_core::take_edit::{TakeEdit, TakeEditKind};
use zonus_app_core::tempo_edit::{TempoGesture, TempoRelease};
use zonus_app_core::track_layout::TAKE_ROW_HEIGHT_DEFAULT;
use zonus_box::Uuid;

use crate::folds_fixture::*;

/// At 120 BPM, 48 kHz: 56 px a second, a beat = 24000 samples = 28 px.
const PLAYHEAD: i64 = 171_000;

#[test]
fn a_take_slid_snaps_to_the_stopped_playhead_nearer_than_the_grid() {
    let mut f = fx();
    f.p.set_comp_expanded(f.cg, true);
    f.a.refresh(&f.p, &f.v);
    f.v.set_snap_targets(true, false, false, true);
    let vox = f.a.lanes()[0];
    let row_h = TAKE_ROW_HEIGHT_DEFAULT;
    let y = (vox.top + vox.base + row_h + row_h / 2) as f32;
    let hit =
        f.a.take_edit_at(&f.p, &f.v, 140.0, y, true)
            .expect("take B");
    assert_eq!(hit.kind, Some(TakeEditKind::Slide));
    let mut e = TakeEdit::press(&f.a, &f.p, hit, 140.0).unwrap();
    // x 200 is 3.571 s = 171428; the beat grid is 3.5 s = 168000, the playhead 171000. Pressed at
    // 2.5 s (120000, on the grid), the take (2 s = 96000) moves by the snapped difference.
    e.drag_to(
        &f.a,
        &f.p,
        &f.v,
        200.0,
        y,
        false,
        Some(PlayheadSnap::stopped(PLAYHEAD)),
    );
    assert_eq!(
        e.now.start,
        96_000 + (PLAYHEAD - 120_000),
        "slid to the playhead: start {} (the grid would give {})",
        e.now.start,
        96_000 + (168_000 - 120_000)
    );
    // No playhead offered (C++ `includePlayhead` false), so the grid.
    e.drag_to(&f.a, &f.p, &f.v, 200.0, y, false, None);
    assert_eq!(
        e.now.start,
        96_000 + 48_000,
        "the grid while rolling: {}",
        e.now.start
    );
}

#[test]
fn a_playing_playhead_is_not_a_snap_target_and_a_stopped_one_is() {
    // The rule is the seam's (C++ `snapSample`: `includePlayhead && snapToPlayhead() &&
    // ! transport.isPlaying()`), so no caller can bypass it.
    let mut f = fx();
    f.v.set_snap_targets(true, false, false, true);
    let v = &f.v;
    let raw = f.a.sample_at_x(&f.p, v, 200.0 + f.a.scroll_x);
    let snap = |ph| f.a.snap_sample(&f.p, v, raw, true, ph, Uuid::nil());
    let stopped = snap(Some(PlayheadSnap::stopped(PLAYHEAD)));
    let rolling = snap(Some(PlayheadSnap::rolling(PLAYHEAD)));
    let absent = snap(None);
    assert_eq!(
        (stopped, rolling, absent),
        (PLAYHEAD, 168_000, 168_000),
        "raw {raw}: stopped {stopped} (want the playhead {PLAYHEAD}), rolling {rolling} and \
         absent {absent} (want the grid 168000)"
    );
}

#[test]
fn a_file_dropped_snaps_to_the_stopped_playhead_and_its_outline_agrees() {
    let mut f = fx();
    f.v.set_snap_targets(true, false, false, true);
    let y = (f.a.lanes()[0].top + 10) as f32;
    let drop = f.a.file_drop_point(
        &f.p,
        &f.v,
        200.0,
        y,
        1000,
        Some(PlayheadSnap::stopped(PLAYHEAD)),
    );
    assert!(
        matches!(drop.target, DropTarget::Track(_)),
        "{:?}",
        drop.target
    );
    assert_eq!(
        drop.at, PLAYHEAD,
        "dropped at {} (the grid is 168000)",
        drop.at
    );
    let none = f.a.file_drop_point(&f.p, &f.v, 200.0, y, 1000, None);
    assert_eq!(none.at, 168_000, "rolling: the grid, got {}", none.at);
}

#[test]
fn a_click_on_the_tempo_lane_snaps_to_the_grid_only() {
    let (mut p, mut v, a) = tempo_fx();
    // x 170 is beat 6.07 = 3.036 s = 145714; a marker at 145000 is nearer than the grid beat 6.
    p.add_marker(145_000, "m", 0, 0);
    let (g, _) = TempoGesture::press(&a, &mut p, &mut v, 170.0, 30.0, 38.0, ClickMods::default());
    let got = g.unwrap().release(&a, &mut p, &v, false);
    assert_eq!(
        got,
        TempoRelease::Locate(3 * SR),
        "grid 144000, not the marker 145000: {got:?}"
    );
}

#[test]
fn a_click_on_the_tempo_lane_truncates_the_grid_sample_as_cpp_does() {
    // C++ `timelineSampleForX` casts seconds * rate to a sample (truncates). At 97 BPM and 48 kHz
    // beat 1 is 29690.72 samples, so a rounding port lands one sample late.
    let (mut p, mut v, a) = tempo_fx_at(97.0);
    let exact = 60.0 / 97.0 * SR as f64;
    assert!(
        exact.fract() >= 0.5,
        "the fixture needs a fraction >= .5: {exact}"
    );
    let (g, _) = TempoGesture::press(&a, &mut p, &mut v, 29.0, 30.0, 38.0, ClickMods::default());
    let got = g.unwrap().release(&a, &mut p, &v, false);
    assert_eq!(
        got,
        TempoRelease::Locate(exact.trunc() as i64),
        "beat 1 is {exact} samples; C++ truncates to {}, got {got:?}",
        exact.trunc() as i64
    );
}

#[test]
fn a_comp_swipe_takes_the_raw_position() {
    let mut f = fx();
    f.p.set_comp_expanded(f.cg, true);
    f.a.refresh(&f.p, &f.v);
    assert!(f.v.is_snap_enabled());
    let raw = |x: f64| f.a.sample_at_x(&f.p, &f.v, x + f.a.scroll_x);
    let mut sw = TakeSwipe::press(&f.a, &f.p, &f.v, f.cg, 0, 100.0).unwrap();
    sw.drag_to(&f.a, &f.p, &f.v, 170.0);
    assert_eq!(
        (sw.from, sw.to),
        (raw(100.0), raw(170.0)),
        "raw samples, not grid ones: {} .. {}",
        sw.from,
        sw.to
    );
}

fn tempo_fx() -> (
    zonus_model::project::Project,
    zonus_app_core::view_state::ViewState,
    zonus_app_core::arrangement::Arrangement,
) {
    tempo_fx_at(120.0)
}

fn tempo_fx_at(
    bpm: f64,
) -> (
    zonus_model::project::Project,
    zonus_app_core::view_state::ViewState,
    zonus_app_core::arrangement::Arrangement,
) {
    let mut p = zonus_model::project::Project::new();
    p.set_sample_rate(SR as f64);
    p.set_tempo(bpm);
    p.graph_mut().clear_history();
    let mut v = zonus_app_core::view_state::ViewState::default();
    v.set_meter_map(p.meter_map());
    let mut a = zonus_app_core::arrangement::Arrangement::default();
    a.refresh(&p, &v);
    a.set_size(&v, 800.0, 400.0);
    (p, v, a)
}
