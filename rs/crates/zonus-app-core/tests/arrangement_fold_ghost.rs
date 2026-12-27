//! The ghost of a take aimed at another open folder (C++ `ArrangementViewPaintGrid.cpp:705`):
//! the incoming take drawn with `drawClip` in a transparency layer at 0.6 -- its waveform, fades,
//! name and gain line -- clamped to the region's window, on the row or the strip it would land on,
//! and outlined in the accent. Rust drew a flat block of the track's colour until 2026-12-07.

use zonus_app_core::take_edit::{SlideTarget, TakeEdit, TakeEditKind};
use zonus_app_core::track_layout::TAKE_ROW_HEIGHT_DEFAULT;
use zonus_box::Uuid;
use zonus_model::schema::key;

use crate::folds_fixture;
use folds_fixture::*;

/// Take B slid out of its folder onto a second track's open folder's strip, held there.
fn aim_take_b_at_a_second_folder(f: &mut Fx) -> Uuid {
    let t2 = f.p.add_track("Second", Uuid::nil());
    let cg2 = f.p.add_comp_group(t2, SR, 4 * SR);
    let other = f.p.add_take(cg2, "c.wav", 0, 10 * SR, "Take C", 0);
    f.p.graph_mut().set(other, key::MEDIA, "c.wav");
    f.p.note_media_length("c.wav", Some(10 * SR));
    f.p.set_comp_expanded(f.cg, true);
    f.p.set_comp_expanded(cg2, true);
    f.a.refresh(&f.p, &f.v);
    let s = f.a.lanes_scene(&f.p, &f.v);
    assert_eq!(s.folds.len(), 2, "both folders open");
    let strip = s.folds[1].strip;
    let base = f.a.lanes()[0];
    let row_y = (base.top + base.base) as f32 + TAKE_ROW_HEIGHT_DEFAULT as f32 + 4.0;
    let hit =
        f.a.take_edit_at(&f.p, &f.v, 140.0, row_y, true)
            .expect("take under the press");
    assert_eq!(hit.take, f.take_b, "the press lands on Take B: {hit:?}");
    let mut edit = TakeEdit::press(&f.a, &f.p, hit, 140.0).expect("slide press");
    assert!(hit.kind == Some(TakeEditKind::Slide), "{hit:?}");
    edit.drag_to(
        &f.a,
        &f.p,
        &f.v,
        196.0,
        strip.0 + strip.1 / 2.0,
        false,
        None,
    );
    assert_eq!(
        edit.away,
        Some(SlideTarget::Comp {
            comp: cg2,
            lane: -1
        }),
        "aimed at the second folder's strip"
    );
    f.a.take_edit = Some(edit);
    cg2
}

#[test]
fn a_take_aimed_at_another_folder_is_ghosted_as_the_clip_it_is() {
    let mut f = fx();
    f.p.set_clip_gain(f.take_b, 0.5);
    let cg2 = aim_take_b_at_a_second_folder(&mut f);
    let s = f.a.lanes_scene(&f.p, &f.v);
    let fold = &s.folds[1];
    assert!(fold.aimed && fold.ghost_in_strip, "{fold:?}");
    let ghost = fold.ghost.clone().expect("a ghost on the strip");

    // The take itself, not a block: its id, name and kind, faded as one ghost.
    assert_eq!(ghost.id, f.take_b);
    assert_eq!(ghost.name, "Take B");
    assert_eq!(ghost.opacity, 0.6, "C++ beginTransparencyLayer (0.6f)");
    assert!(!ghost.selected);
    // Its gain line by the clip's own rule: 0.40 away from unity (C++ `drawClip`).
    assert!(
        (ghost.gain_line.1 - 0.40).abs() < 1e-6,
        "{:?}",
        ghost.gain_line
    );
    assert!(
        ghost.gain_line.0 >= ghost.y && ghost.gain_line.0 <= ghost.y + ghost.h,
        "the gain line inside the ghost: {ghost:?}"
    );

    // Where it lands: the take's window clamped to the second region, on the strip.
    let edit = f.a.take_edit.as_ref().unwrap();
    let tc = f.p.time_conv();
    let b = f.p.graph().get_box(cg2).unwrap();
    let rs = zonus_model::boxtime::start(b, &tc);
    let re = rs + zonus_model::boxtime::loop_length(b, &tc);
    let (vs, ve) = (
        edit.now.start.max(rs),
        (edit.now.start + edit.now.length).min(re),
    );
    let px = |s: i64| (f.a.x_of_sample(&f.p, &f.v, s) as f64 - f.a.scroll_x) as f32;
    assert!(
        (ghost.x - px(vs)).abs() <= 1.0 && (ghost.x + ghost.w - px(ve)).abs() <= 1.0,
        "the window clamped to the region: ghost {}..{}, window {}..{}",
        ghost.x,
        ghost.x + ghost.w,
        px(vs),
        px(ve)
    );
    let pad = if fold.strip.1 > 20.0 { 1.0 } else { 0.0 };
    assert_eq!(
        (ghost.y, ghost.h),
        (fold.strip.0 + pad, fold.strip.1 - 2.0 * pad),
        "on the strip"
    );
}

#[test]
fn the_folder_ghosts_fades_and_body_follow_the_take() {
    use zonus_model::project::WaveformDisplay::{Coloured, Plain, Spectrogram};
    let mut f = fx();
    f.p.set_clip_fade_in(f.take_b, SR / 4, 1);
    f.p.set_clip_fade_out(f.take_b, SR / 4, 1);
    aim_take_b_at_a_second_folder(&mut f);
    let ghost = f.a.lanes_scene(&f.p, &f.v).folds[1]
        .ghost
        .clone()
        .expect("a ghost");
    assert!(
        ghost.fades.0 > 0.0 && ghost.fades.1 > 0.0,
        "its fades drawn: {:?}",
        ghost.fades
    );
    assert!(
        !ghost.fade_paths[0].is_empty() && !ghost.fade_paths[1].is_empty(),
        "and their curves"
    );
    for mode in [Coloured, Spectrogram, Plain] {
        f.p.set_clip_waveform_display(&[f.take_b], Some(mode));
        let ghost = f.a.lanes_scene(&f.p, &f.v).folds[1]
            .ghost
            .clone()
            .expect("a ghost");
        assert_eq!(ghost.spectral_body, mode != Plain, "ghost body in {mode:?}");
    }
}
