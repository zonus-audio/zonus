//! Take folders under their tracks (C++ `takeFolderExtra`, the comp loop of `paintComps`,
//! `hitTestCompDisclosure`): how much room an open folder takes, where its takes are drawn, what
//! the active comp leaves dimmed, and the triangle that opens it.

use zonus_app_core::arrangement::{ClipBox, ClipKind};
use zonus_app_core::arrangement_folds::take_window;
use zonus_app_core::track_layout::{
    DEFAULT_TRACK_HEIGHT, NEW_LANE_DROP_H, TAKE_ROW_HEIGHT_DEFAULT,
};
use zonus_model::schema::key;
use zonus_model::timeline::CompSegment;

use crate::folds_fixture;
use folds_fixture::*;

#[test]
fn an_open_folder_adds_its_rows_and_the_drop_strip_under_the_track() {
    let mut f = fx();
    let lane = f.a.lanes()[0];
    assert_eq!(lane.height, DEFAULT_TRACK_HEIGHT, "shut, it takes no room");
    f.p.set_comp_expanded(f.cg, true);
    f.a.refresh(&f.p, &f.v);
    let lane = f.a.lanes()[0];
    assert_eq!(
        lane.height,
        DEFAULT_TRACK_HEIGHT + 2 * TAKE_ROW_HEIGHT_DEFAULT + NEW_LANE_DROP_H,
        "two rows and the strip"
    );
    assert_eq!(
        lane.base, DEFAULT_TRACK_HEIGHT,
        "the clips keep their own lane"
    );
    f.a.set_take_row_base(&f.v, 80);
    assert_eq!(
        f.a.lanes()[0].height,
        DEFAULT_TRACK_HEIGHT + 2 * 80 + NEW_LANE_DROP_H,
        "the app-wide row height"
    );
    f.a.set_take_row_base(&f.v, 500);
    assert_eq!(
        f.a.lanes()[0].height - DEFAULT_TRACK_HEIGHT - NEW_LANE_DROP_H,
        2 * 160,
        "clamped as C++ clamps it"
    );
}

/// C++ makes a take row only for a take it builds a clip for (`ensureLanes` in the reconcile), so
/// `getNumLanes` -- the folder's rows, its height, what a click hits -- counts takes that play: a
/// last row whose take has no file is gone, a middle one stays (a row above it needs it) but holds
/// no take.
#[test]
fn a_row_whose_take_has_no_file_is_not_a_row() {
    let mut f = fx();
    f.p.set_comp_expanded(f.cg, true);
    f.p.note_missing_media("b.wav");
    f.a.refresh(&f.p, &f.v);
    let rows = zonus_app_core::track_layout::take_lane_count(&f.p, f.cg);
    let lane = f.a.lanes()[0];
    println!("rows {rows}, lane height {}", lane.height);
    assert_eq!(rows, 1, "the last row's only take is missing");
    assert_eq!(
        lane.height,
        DEFAULT_TRACK_HEIGHT + TAKE_ROW_HEIGHT_DEFAULT + NEW_LANE_DROP_H,
        "one row and the strip"
    );
    assert_eq!(
        zonus_app_core::arrangement_folds::first_take_on(&f.p, f.cg, 1),
        None,
        "no clip is built for it"
    );
}

#[test]
fn a_take_is_drawn_through_the_window_it_plays_and_the_unused_parts_are_dimmed() {
    let mut f = fx();
    let w = take_window(&f.p, f.take_b, SR).unwrap();
    assert_eq!(
        (w.start, w.offset, w.length),
        (2 * SR, 0, 10 * SR),
        "the region's start plus its slide"
    );
    f.p.set_comp_expanded(f.cg, true);
    f.a.refresh(&f.p, &f.v);
    let s = f.a.lanes_scene(&f.p, &f.v);
    assert_eq!(s.folds.len(), 1);
    let fold = &s.folds[0];
    let base = DEFAULT_TRACK_HEIGHT as f32;
    let row = TAKE_ROW_HEIGHT_DEFAULT as f32;
    assert_eq!(
        (fold.x, fold.y, fold.w),
        (56.0, base, 224.0),
        "under the comp's region"
    );
    assert_eq!(fold.rows, [(base, row), (base + row, row)]);
    assert_eq!(fold.strip, (base + 2.0 * row, NEW_LANE_DROP_H as f32));
    assert_eq!(fold.splices, [168.0], "the splice at 3 s");
    assert_eq!(
        fold.dims,
        [
            (168.0, base + 1.0, 112.0, row - 2.0),
            (56.0, base + row + 1.0, 112.0, row - 2.0),
        ],
        "A unused after 3 s, B before it"
    );
    let take = |id| s.clips.iter().find(|c| c.id == id).unwrap();
    let (a, b) = (take(f.take_a), take(f.take_b));
    assert_eq!(
        (a.x, a.y, a.w),
        (56.0, base + 1.0, 224.0),
        "cut to the region"
    );
    assert_eq!(
        (b.x, b.y, b.w),
        (112.0, base + row + 1.0, 168.0),
        "slid a second"
    );
    assert_eq!((a.kind, a.name.as_str()), (ClipKind::Audio, "Take A"));
    let comp = s.clips.iter().find(|c| c.id == f.cg).unwrap();
    assert_eq!(
        comp.disclosure,
        Some((68.0, 5.0, true)),
        "the triangle 12 px into the comp, pointing down"
    );
}

#[test]
fn a_take_slid_onto_a_track_has_a_base_lane_drop_ghost() {
    use zonus_app_core::take_edit::{TakeEdit, TakeEditKind, TakeHit};

    let mut f = fx();
    let target = f.p.add_track("Target", zonus_box::Uuid::nil());
    f.p.set_comp_expanded(f.cg, true);
    f.a.refresh(&f.p, &f.v);
    let target_lane =
        f.a.lanes()
            .iter()
            .find(|lane| f.a.rows.tracks[lane.index].id == target)
            .copied()
            .expect("target lane");
    let hit = TakeHit {
        comp: f.cg,
        take: f.take_b,
        lane: 1,
        kind: Some(TakeEditKind::Slide),
    };
    let mut edit = TakeEdit::press(&f.a, &f.p, hit, 140.0).expect("slide press");
    assert!(hit.kind == Some(TakeEditKind::Slide), "{hit:?}");
    edit.drag_to(
        &f.a,
        &f.p,
        &f.v,
        196.0,
        (target_lane.top + target_lane.base / 2) as f32,
        false,
        None,
    );
    f.a.take_edit = Some(edit);

    let scene = f.a.lanes_scene(&f.p, &f.v);
    println!(
        "target={target:?}, lane={target_lane:?}, ghost={:?}",
        scene.track_ghost
    );
    let ghost = scene.track_ghost.expect("track drop ghost");
    assert_eq!(
        (ghost.id, ghost.x, ghost.y, ghost.w, ghost.h),
        (
            f.take_b,
            168.0,
            target_lane.top as f32 + 1.0,
            10.0 * 56.0,
            target_lane.base as f32 - 2.0,
        ),
        "take window on the target base lane: {ghost:?}"
    );
    assert!(
        scene.clips.iter().any(|clip| clip.id == f.take_b),
        "the source take remains in its comp until release"
    );
    use zonus_model::project::WaveformDisplay::{Coloured, Plain, Spectrogram};
    for mode in [Coloured, Spectrogram, Plain] {
        f.p.set_clip_waveform_display(&[f.take_b], Some(mode));
        let ghost = f.a.lanes_scene(&f.p, &f.v).track_ghost.unwrap();
        assert_eq!(ghost.spectral_body, mode != Plain, "ghost body in {mode:?}");
        assert_eq!(ghost.opacity, 0.6, "ghost opacity in {mode:?}");
    }
}

/// What a take slid onto a track shows while held and what its release makes.
#[derive(Debug)]
struct Slide {
    ghost: Option<ClipBox>,
    /// The window the held gesture shows: (start, length, offset) in samples.
    shown: (i64, i64, i64),
    /// The clip the release created: (start, length, offset) in samples.
    made: (i64, i64, i64),
    /// Its start and end as the lanes strip puts them, in pixels.
    made_px: (f32, f32),
}

/// A take slid out of its comp onto `target`'s base lane, as the app does it: the press found by
/// `take_edit_at`, the drag, the scene drawn while held, then the release.
fn slide_take_to_track(f: &mut Fx, target: zonus_box::Uuid) -> Slide {
    use zonus_app_core::take_edit::{TakeEdit, TakeEditKind};

    let lane =
        f.a.lanes()
            .iter()
            .find(|lane| f.a.rows.tracks[lane.index].id == target)
            .copied()
            .expect("target lane");
    // Take B's row 1: a press on its body with ⌥ held, which starts a slide.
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
        (lane.top + lane.base / 2) as f32,
        false,
        None,
    );
    f.a.take_edit = Some(edit);
    let ghost = f.a.lanes_scene(&f.p, &f.v).track_ghost;
    let edit = f.a.take_edit.take().expect("the gesture is held");
    let shown = (edit.now.start, edit.now.length, edit.now.offset);
    let before = f.p.clip_ids(target);
    assert!(edit.release(&mut f.p), "the release commits");
    let made_ids: Vec<_> =
        f.p.clip_ids(target)
            .into_iter()
            .filter(|id| !before.contains(id))
            .collect();
    assert_eq!(made_ids.len(), 1, "one clip made: {made_ids:?}");
    let b = f.p.graph().get_box(made_ids[0]).unwrap();
    let tc = f.p.time_conv();
    let (start, length) = (
        zonus_model::boxtime::start(b, &tc),
        zonus_model::boxtime::length(b, &tc),
    );
    let px = |s: i64| (f.a.x_of_sample(&f.p, &f.v, s) as f64 - f.a.scroll_x) as f32;
    Slide {
        ghost,
        shown,
        made: (start, length, zonus_model::boxtime::offset(b, &tc)),
        made_px: (px(start), px(start + length)),
    }
}

fn freeze(f: &mut Fx, track: zonus_box::Uuid, dir: &std::path::Path) {
    use zonus_engine::buffer::AudioBuffer;
    f.p.set_freeze_dir(Some(dir));
    let file = zonus_model::freeze_files::file_for(f.p.project_id(), track, f.p.freeze_dir());
    let audio = AudioBuffer::new(1, (30 * SR) as usize);
    zonus_engine::freeze_store::write(&file, &audio, SR as f64, 0).unwrap();
    f.p.set_track_frozen(track, true);
    f.a.refresh(&f.p, &f.v);
}

#[test]
fn the_take_drop_ghost_is_what_the_release_commits_on_a_live_and_on_a_frozen_track() {
    for frozen in [false, true] {
        let mut f = fx();
        let target = f.p.add_track("Target", zonus_box::Uuid::nil());
        f.p.set_comp_expanded(f.cg, true);
        let dir = std::env::temp_dir().join(format!("zonus-ghost-{frozen}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        f.a.refresh(&f.p, &f.v);
        if frozen {
            freeze(&mut f, target, &dir);
            assert_eq!(
                f.a.lanes_scene(&f.p, &f.v).frozen.len(),
                1,
                "the target lane draws its render"
            );
        }
        let slide = slide_take_to_track(&mut f, target);
        let ghost = slide
            .ghost
            .clone()
            .unwrap_or_else(|| panic!("frozen={frozen}: no ghost while held: {slide:?}"));
        println!(
            "frozen={frozen}: ghost x={} w={}, shown (start,length,offset)={:?}; release made {:?} at px {:?}",
            ghost.x, ghost.w, slide.shown, slide.made, slide.made_px
        );
        assert_eq!(
            slide.shown, slide.made,
            "frozen={frozen}: the held window is what the release commits"
        );
        assert_eq!(
            (ghost.x, ghost.x + ghost.w),
            slide.made_px,
            "frozen={frozen}: the ghost covers the span of the clip made"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }
}

#[test]
fn the_triangle_opens_and_shuts_the_folder() {
    let f = fx();
    assert_eq!(f.a.comp_disclosure_at(&f.p, &f.v, 70.0, 10.0), Some(f.cg));
    assert_eq!(
        f.a.comp_disclosure_at(&f.p, &f.v, 100.0, 10.0),
        None,
        "the name is not it"
    );
    assert_eq!(f.a.comp_disclosure_at(&f.p, &f.v, 70.0, 40.0), None);
}

#[test]
fn the_comp_result_plays_its_segments_from_their_takes_and_names_its_comps() {
    let mut f = fx();
    // Peak summaries for both files, so the parts have columns to draw.
    let dir = std::env::temp_dir().join(format!("zonus-folds-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let (media, peaks) = (dir.join("media"), dir.join("peaks"));
    std::fs::create_dir_all(&media).unwrap();
    std::fs::create_dir_all(&peaks).unwrap();
    let mut w = zonus_media::peaks::WaveformPeaks::default();
    w.build(&[vec![0.5f32; 10 * SR as usize]]);
    for stem in ["a", "b"] {
        std::fs::write(peaks.join(format!("{stem}.wfc")), w.to_bytes()).unwrap();
    }
    f.p.set_media_folders(&media, &peaks);
    f.a.refresh(&f.p, &f.v);
    let s = f.a.lanes_scene(&f.p, &f.v);
    let comp = s.clips.iter().find(|c| c.id == f.cg).unwrap();
    let body = comp.comp.as_ref().expect("a comp's body");
    assert_eq!(
        body.chips,
        [("A".to_string(), true)],
        "one comp, playing, named by its letter"
    );
    assert_eq!(body.takes, 2);
    assert_eq!(body.splices, [168.0], "where A hands over to B");
    let spans: Vec<(f32, usize)> = body
        .parts
        .iter()
        .map(|p| (p.x, p.wave.cols.len()))
        .collect();
    assert_eq!(
        spans,
        [(58.0, 110), (168.0, 110)],
        "1-3 s from A, 3-5 s from B, inset 2 px only at the block's own ends"
    );
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn a_swipe_paints_its_take_over_the_range_and_a_click_takes_the_part() {
    use zonus_app_core::clip_swipe::TakeSwipe;
    let mut f = fx();
    f.v.set_snap_enabled(false);
    f.p.set_comp_expanded(f.cg, true);
    f.a.refresh(&f.p, &f.v);
    let base = DEFAULT_TRACK_HEIGHT as f32;
    let row = TAKE_ROW_HEIGHT_DEFAULT as f32;
    let (row0, row1) = (base + row / 2.0, base + row * 1.5);
    assert_eq!(f.a.take_lane_at(&f.p, &f.v, 100.0, row0), Some((f.cg, 0)));
    assert_eq!(f.a.take_lane_at(&f.p, &f.v, 100.0, row1), Some((f.cg, 1)));
    assert_eq!(
        f.a.take_lane_at(&f.p, &f.v, 30.0, row0),
        None,
        "before the region"
    );
    assert_eq!(
        f.a.take_lane_at(&f.p, &f.v, 100.0, base + 2.0 * row + 4.0),
        None,
        "the strip"
    );
    let seg = |from, to, lane| CompSegment { from, to, lane };

    // A swipe on A's row over 3-4 s.
    let mut sw = TakeSwipe::press(&f.a, &f.p, &f.v, f.cg, 0, 168.0).unwrap();
    sw.drag_to(&f.a, &f.p, &f.v, 224.0);
    f.a.swipe = Some(sw.clone());
    let s = f.a.lanes_scene(&f.p, &f.v);
    assert_eq!(
        s.folds[0].swipe,
        Some((168.0, base + 1.0, 56.0, row - 2.0)),
        "drawn while swiping"
    );
    assert!(sw.release(&mut f.p));
    assert_eq!(
        f.p.comp_segments(f.cg),
        [
            seg(SR, 3 * SR, 0),
            seg(3 * SR, 4 * SR, 0),
            seg(4 * SR, 5 * SR, 1)
        ],
        "A over 3-4 s, B keeps the rest of its part"
    );
    f.p.undo();
    assert_eq!(
        f.p.comp_segments(f.cg),
        [seg(SR, 3 * SR, 0), seg(3 * SR, 5 * SR, 1)],
        "one undo step"
    );

    // A click on B's row at 2 s: B takes the part under it, 1-3 s.
    let sw = TakeSwipe::press(&f.a, &f.p, &f.v, f.cg, 1, 112.0).unwrap();
    assert!(sw.release(&mut f.p));
    assert_eq!(
        f.p.comp_segments(f.cg),
        [seg(SR, 3 * SR, 1), seg(3 * SR, 5 * SR, 1)]
    );

    // Not comped: a click makes the take the one that plays the whole region.
    f.p.set_comp_segments(f.cg, &[]);
    let sw = TakeSwipe::press(&f.a, &f.p, &f.v, f.cg, 1, 112.0).unwrap();
    assert!(sw.release(&mut f.p));
    assert_eq!(f.p.active_take(f.cg), 1);
    assert!(f.p.comp_segments(f.cg).is_empty());
}

#[test]
fn each_take_row_has_its_mute_solo_and_star_under_the_takes_name() {
    use zonus_app_core::arrangement_folds::TakeControl;
    let mut f = fx();
    f.p.set_comp_expanded(f.cg, true);
    f.p.set_clip_muted(f.take_b, true);
    f.p.set_clip_rating(f.take_a, 1);
    f.a.refresh(&f.p, &f.v);
    let s = f.a.lanes_scene(&f.p, &f.v);
    let c = &s.folds[0].controls;
    let base = DEFAULT_TRACK_HEIGHT as f32;
    let row = TAKE_ROW_HEIGHT_DEFAULT as f32;
    assert_eq!(c.len(), 2);
    assert_eq!(
        (c[0].take, c[0].frame, c[0].mute, c[0].solo, c[0].star),
        (
            f.take_a,
            (56.0, base + 18.0, 49.0, 15.0),
            (58.0, base + 19.0, 13.0, 13.0),
            (74.0, base + 19.0, 13.0, 13.0),
            (90.0, base + 19.0, 13.0, 13.0)
        ),
        "18 px under the row's top, at the region's left edge: M, S, star (C++ `takeControlRects`)"
    );
    assert_eq!((c[0].muted, c[0].starred), (false, true));
    assert_eq!(
        (c[1].take, c[1].muted, c[1].starred),
        (f.take_b, true, false)
    );
    assert_eq!(c[1].mute.1, base + row + 19.0);
    assert_eq!(
        f.a.take_control_at(&f.p, &f.v, 60.0, base + 25.0),
        Some((f.take_a, TakeControl::Mute))
    );
    assert_eq!(
        f.a.take_control_at(&f.p, &f.v, 80.0, base + row + 25.0),
        Some((
            f.take_b,
            TakeControl::Solo {
                comp: f.cg,
                lane: 1
            }
        ))
    );
    assert_eq!(
        f.a.take_control_at(&f.p, &f.v, 96.0, base + row + 25.0),
        Some((f.take_b, TakeControl::Star))
    );
    assert_eq!(
        f.a.take_control_at(&f.p, &f.v, 120.0, base + 25.0),
        None,
        "the take's body"
    );
}

#[test]
fn a_take_is_trimmed_faded_and_slid_in_its_row_and_stored_as_it_was_dragged() {
    use zonus_app_core::take_edit::{TakeEdit, TakeEditKind};
    let mut f = fx();
    f.v.set_snap_enabled(false);
    f.p.set_comp_expanded(f.cg, true);
    f.a.refresh(&f.p, &f.v);
    let base = DEFAULT_TRACK_HEIGHT as f32;
    let row = TAKE_ROW_HEIGHT_DEFAULT as f32;
    let (top0, mid1) = (base + 5.0, base + row * 1.5);
    let kind = |f: &Fx, x, y, alt| f.a.take_edit_at(&f.p, &f.v, x, y, alt).and_then(|h| h.kind);
    // A starts at the region's start (x 56), B a second later (x 112); both run past its end.
    assert_eq!(
        kind(&f, 57.0, base + 30.0, false),
        Some(TakeEditKind::TrimLeft)
    );
    assert_eq!(
        kind(&f, 62.0, top0, false),
        Some(TakeEditKind::FadeIn),
        "the fade grip, top band"
    );
    assert_eq!(
        kind(&f, 275.0, top0, false),
        Some(TakeEditKind::FadeOut),
        "at the VISIBLE end"
    );
    assert_eq!(kind(&f, 150.0, base + 30.0, false), None, "the body swipes");
    assert_eq!(
        kind(&f, 150.0, mid1, true),
        Some(TakeEditKind::Slide),
        "with ⌥ it slides"
    );

    // B's left edge half a second in: the audio stays put, the store says so.
    let hit = f.a.take_edit_at(&f.p, &f.v, 112.0, mid1, false).unwrap();
    let mut e = TakeEdit::press(&f.a, &f.p, hit, 112.0).unwrap();
    e.drag_to(&f.a, &f.p, &f.v, 140.0, mid1, false, None);
    assert!(e.release(&mut f.p));
    let w = take_window(&f.p, f.take_b, SR).unwrap();
    assert_eq!(
        (w.start, w.offset, w.length),
        (5 * SR / 2, SR / 2, 19 * SR / 2)
    );

    // A's fade-out from where it is visible, 5 s, back to 4 s.
    let hit = f.a.take_edit_at(&f.p, &f.v, 275.0, top0, false).unwrap();
    let mut e = TakeEdit::press(&f.a, &f.p, hit, 275.0).unwrap();
    e.drag_to(&f.a, &f.p, &f.v, 224.0, top0, false, None);
    assert!(e.release(&mut f.p));
    assert_eq!(take_window(&f.p, f.take_a, SR).unwrap().fade_out, SR);

    // ⌥ B half a second later, dropped on the strip under the rows: a row of its own.
    let hit = f.a.take_edit_at(&f.p, &f.v, 200.0, mid1, true).unwrap();
    let mut e = TakeEdit::press(&f.a, &f.p, hit, 200.0).unwrap();
    let strip = base + 2.0 * row + 6.0;
    e.drag_to(&f.a, &f.p, &f.v, 228.0, strip, false, None);
    assert_eq!(e.target_lane, Some(2), "the strip means a new row");
    f.a.take_edit = Some(e.clone());
    let s = f.a.lanes_scene(&f.p, &f.v);
    let b = s.clips.iter().find(|c| c.id == f.take_b).unwrap();
    assert_eq!(
        (b.x, b.y),
        (168.0, base + 2.0 * row + 1.0),
        "drawn where it would land"
    );
    f.a.take_edit = None;
    assert!(e.release(&mut f.p));
    assert_eq!(
        f.p.take_lane(f.take_b),
        1,
        "a row of its own -- row 1, emptied by the move, is compacted away"
    );
    assert_eq!(take_window(&f.p, f.take_b, SR).unwrap().start, 3 * SR);
}

mod menus {
    use super::*;
    use zonus_app_core::comp_menus::{self as cm, CompMenuOutcome as O, CompMenuTarget as T};
    use zonus_app_core::menu_rows::MenuRow;
    use zonus_app_core::take_edit::TakeEditKind;

    fn has(rows: &[MenuRow], want: u32) -> Option<bool> {
        rows.iter().find_map(|r| match r {
            MenuRow::Item { id, enabled, .. } if *id == want => Some(*enabled),
            MenuRow::Submenu { rows, .. } => has(rows, want),
            _ => None,
        })
    }

    #[test]
    fn a_takes_menu_offers_its_fades_by_where_it_was_clicked_and_each_choice_acts() {
        let mut f = fx();
        let body = T::Take {
            comp: f.cg,
            take: f.take_a,
            zone: None,
        };
        let rows = cm::comp_menu(&f.p, body);
        assert_eq!(rows[0], MenuRow::Header("Take A".into()));
        assert_eq!(
            has(&rows, cm::TAKE_FADE_IN_SHAPE),
            Some(true),
            "in a submenu"
        );
        assert_eq!(
            has(&rows, cm::TAKE_REMOVE_FADES),
            Some(false),
            "no fades yet"
        );
        let fade_in = T::Take {
            comp: f.cg,
            take: f.take_a,
            zone: Some(TakeEditKind::FadeIn),
        };
        let rows = cm::comp_menu(&f.p, fade_in);
        assert_eq!(
            has(&rows, cm::TAKE_FADE_OUT_SHAPE),
            None,
            "only the fade clicked"
        );

        f.p.set_clip_fade_in(f.take_a, SR / 2, 1);
        assert_eq!(
            cm::perform(&mut f.p, fade_in, cm::TAKE_FADE_IN_SHAPE + 2),
            O::Edited
        );
        let b = f.p.graph().get_box(f.take_a).unwrap();
        assert_eq!(b.get(key::FADE_IN_CURVE).to_int(), 2, "the shape set");
        assert_eq!(cm::perform(&mut f.p, body, cm::TAKE_LOOP), O::Edited);
        let b = f.p.graph().get_box(f.take_a).unwrap();
        assert!(b.get(key::LOOP_ENABLED).to_bool());
        assert_eq!(cm::perform(&mut f.p, body, cm::TAKE_RENAME), O::Rename);
        assert_eq!(cm::perform(&mut f.p, body, cm::TAKE_DELETE), O::Edited);
        assert_eq!(f.p.take_ids(f.cg), [f.take_b], "deleted");
    }

    #[test]
    fn a_chips_menu_duplicates_and_never_deletes_the_last_comp() {
        let mut f = fx();
        let chip = T::Chip {
            comp: f.cg,
            index: 0,
        };
        let rows = cm::comp_menu(&f.p, chip);
        assert_eq!(rows[0], MenuRow::Header("Comp A".into()));
        assert_eq!(has(&rows, cm::CHIP_DELETE), Some(false), "the only comp");
        assert_eq!(cm::perform(&mut f.p, chip, cm::CHIP_DELETE), O::Nothing);
        assert_eq!(cm::perform(&mut f.p, chip, cm::CHIP_DUPLICATE), O::Edited);
        assert_eq!(f.p.comps(f.cg).len(), 2);
        assert_eq!(cm::comp_label(&f.p, f.cg, 1), "B");
        assert_eq!(cm::perform(&mut f.p, chip, cm::CHIP_DELETE), O::Edited);
        assert_eq!(f.p.comps(f.cg).len(), 1);
    }

    #[test]
    fn a_comp_results_menu_renames_quantizes_mutes_and_sets_its_crossfade() {
        use zonus_app_core::clip_hit::{ClipHit, ClipZone};
        use zonus_app_core::clip_menu as clm;
        let mut f = fx();
        let hit = ClipHit {
            id: f.cg,
            kind: ClipKind::Comp,
            zone: ClipZone::Body,
            track: 0,
            neighbor: None,
        };
        let rows = clm::clip_menu(&f.p, &f.v, &hit, false, None);
        assert_eq!(has(&rows, clm::RENAME), Some(true));
        assert_eq!(
            has(&rows, zonus_app_core::commands::QUANTIZE_STARTS.0),
            Some(true)
        );
        assert_eq!(has(&rows, clm::XFADE + 2), Some(true), "10 ms offered");
        assert!(clm::perform(&mut f.p, &f.v, &hit, clm::MUTE));
        let b = f.p.graph().get_box(f.cg).unwrap();
        assert!(b.get(key::MUTED).to_bool(), "the comp is muted");
        assert!(clm::perform(&mut f.p, &f.v, &hit, clm::XFADE + 3));
        assert_eq!(f.p.comp_xfade(f.cg), SR / 50, "20 ms");
        let ticked = |rows: &[MenuRow]| {
            rows.iter().find_map(|r| match r {
                MenuRow::Item {
                    id,
                    checked: Some(true),
                    ..
                } if (clm::XFADE..clm::XFADE + 5).contains(id) => Some(*id - clm::XFADE),
                _ => None,
            })
        };
        assert_eq!(
            ticked(&clm::clip_menu(&f.p, &f.v, &hit, false, None)),
            Some(3),
            "20 ms ticked"
        );
        assert!(clm::perform(&mut f.p, &f.v, &hit, clm::XFADE_DEFAULT));
        assert_eq!(f.p.comp_xfade_ms(), 20.0, "new comps get it");
        assert!(clm::perform(&mut f.p, &f.v, &hit, clm::XFADE_SHAPE + 2));
        assert_eq!(f.p.comp_xfade_curve(), 2, "the project's shape");

        // Quantize: moved 0.1 s off the beat (1 s is beat 2 at 120 BPM), it goes back onto it.
        f.p.move_comp(f.cg, SR / 10, 0, &[0]);
        f.v.set_selection(Vec::new(), vec![f.cg]);
        let step = f.v.snap_step_at(0.0);
        assert!(zonus_app_core::clip_commands::quantize_starts(
            &mut f.p, &f.v
        ));
        let tc = f.p.time_conv();
        let start = zonus_model::boxtime::start(f.p.graph().get_box(f.cg).unwrap(), &tc);
        assert_eq!(start, SR, "1.1 s on a grid of {step} beats");
    }

    #[test]
    fn a_takes_name_field_lies_along_the_top_of_its_block() {
        let mut f = fx();
        f.p.set_comp_expanded(f.cg, true);
        f.a.refresh(&f.p, &f.v);
        let s = f.a.lanes_scene(&f.p, &f.v);
        let c = s.clips.iter().find(|c| c.id == f.take_a).unwrap().clone();
        let r = f.a.take_name_rect(&f.p, &f.v, f.take_a).unwrap();
        assert_eq!(r, (c.x + 2.0, c.y + 1.0, c.w - 4.0, 16.0), "block {c:?}");
    }
}

/// C++ draws the take-drop ghost with `drawClip`, so its gain line follows the clip's own rule
/// (`ArrangementViewPaint.cpp:684`): 0.40 away from unity gain, 0.18 at unity, halved when muted.
#[test]
fn the_take_drop_ghosts_gain_line_follows_the_clips_own_alpha_rule() {
    let mut seen = Vec::new();
    for (gain, muted, want) in [
        (1.0, false, 0.18_f32),
        (0.5, false, 0.40),
        (0.5, true, 0.20),
        (1.0, true, 0.09),
    ] {
        let mut f = fx();
        let target = f.p.add_track("Target", zonus_box::Uuid::nil());
        f.p.set_comp_expanded(f.cg, true);
        f.p.set_clip_gain(f.take_b, gain);
        f.p.graph_mut().set(f.take_b, key::MUTED, muted);
        f.a.refresh(&f.p, &f.v);
        let ghost = slide_take_to_track(&mut f, target)
            .ghost
            .expect("a ghost while held");
        seen.push((gain, muted, ghost.gain_line.1, want));
    }
    for (gain, muted, got, want) in &seen {
        assert!(
            (got - want).abs() < 1e-6,
            "gain {gain}, muted {muted}: ghost gain line alpha {got}, C++ {want} (all: {seen:?})"
        );
    }
}
