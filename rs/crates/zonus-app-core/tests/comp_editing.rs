//! Editing a comp in the arrangement (C++ `ArrangementView`'s splice grab, the fold's bottom edge,
//! the compact chip switcher): splices dragged, removed and nudged, takes assigned by key, a fold
//! resized, a comp picked from the dropdown.

use zonus_app_core::track_layout::{NEW_LANE_DROP_H, TAKE_ROW_HEIGHT_DEFAULT};
use zonus_app_core::view_state::ViewState;
use zonus_model::schema::key;
use zonus_model::timeline::CompSegment;

use crate::folds_fixture;
use folds_fixture::*;

mod splices {
    use super::*;
    use zonus_app_core::comp_edit::{self as ce, SpliceDrag, SpliceHit};

    fn seg(from: i64, to: i64, lane: i32) -> CompSegment {
        CompSegment { from, to, lane }
    }

    #[test]
    fn a_splice_is_grabbed_within_4_px_and_dragged_inside_its_parts() {
        let f = fx();
        let mut v = ViewState::default();
        v.set_meter_map(f.p.meter_map());
        v.set_snap_enabled(false);
        let lane = f.a.lanes()[0];
        let y = (lane.top + lane.base / 2) as f32;
        // The splice at 3 s is x 168 (56 px a second).
        let hit = f.a.splice_at(&f.p, &v, 171.0, y).expect("the splice");
        assert_eq!(
            hit,
            SpliceHit {
                comp: f.cg,
                left: 0
            }
        );
        assert_eq!(f.a.splice_at(&f.p, &v, 175.0, y), None, "7 px off");
        let mut p = f.p;
        let mut d = SpliceDrag::press(&p, hit);
        d.drag_to(&f.a, &p, &v, 224.0, false, None);
        assert_eq!(
            d.now,
            [seg(SR, 4 * SR, 0), seg(4 * SR, 5 * SR, 1)],
            "moved to 4 s"
        );
        d.drag_to(&f.a, &p, &v, 500.0, false, None);
        assert_eq!(
            d.now[1],
            seg(5 * SR - 1, 5 * SR, 1),
            "never merged by a drag"
        );
        d.drag_to(&f.a, &p, &v, 224.0, false, None);
        assert!(d.release(&mut p));
        assert_eq!(p.comp_segments(f.cg)[0].to, 4 * SR);
        p.undo();
        assert_eq!(p.comp_segments(f.cg)[0].to, 3 * SR, "one undo");
    }

    #[test]
    fn a_phantom_splice_goes_a_real_one_stays_and_the_keys_act_at_the_playhead() {
        let mut f = fx();
        let mut v = ViewState::default();
        let hit = SpliceHit {
            comp: f.cg,
            left: 0,
        };
        assert!(
            !ce::remove_phantom_splice(&mut f.p, hit),
            "two takes: a real splice"
        );
        f.p.set_comp_segments(f.cg, &[seg(SR, 3 * SR, 1), seg(3 * SR, 5 * SR, 1)]);
        assert!(ce::remove_phantom_splice(&mut f.p, hit));
        assert_eq!(f.p.comp_segments(f.cg), [seg(SR, 5 * SR, 1)]);

        f.p.set_comp_segments(f.cg, &[seg(SR, 3 * SR, 0), seg(3 * SR, 5 * SR, 1)]);
        assert!(
            !ce::nudge_splice(&mut f.p, &v, 2 * SR, 1),
            "no comp selected"
        );
        v.set_selection(Vec::new(), vec![f.cg]);
        assert!(
            !ce::nudge_splice(&mut f.p, &v, 6 * SR, 1),
            "the playhead outside it"
        );
        assert!(ce::nudge_splice(&mut f.p, &v, 2 * SR, 1));
        assert_eq!(
            f.p.comp_segments(f.cg)[0].to,
            3 * SR + SR / 100,
            "10 ms later"
        );
        // Take 1 (lane 0) over the part under the playhead at 4 s.
        assert!(ce::assign_take(&mut f.p, &v, 4 * SR, 0));
        assert!(
            f.p.comp_segments(f.cg).iter().all(|s| s.lane == 0),
            "{:?}",
            f.p.comp_segments(f.cg)
        );
        assert!(!ce::assign_take(&mut f.p, &v, 4 * SR, 5), "no take 6");
    }
}

mod fold_resize {
    use super::*;
    use zonus_app_core::fold_resize::FoldResize;

    #[test]
    fn a_folds_bottom_edge_resizes_its_rows_live_and_keeps_them_on_the_release() {
        let mut f = fx();
        f.p.set_comp_expanded(f.cg, true);
        f.a.refresh(&f.p, &f.v);
        let lane = f.a.lanes()[0];
        // Two rows of 54 and the 14 px drop strip under the track's own lane.
        let bottom = (lane.top + lane.base + 2 * TAKE_ROW_HEIGHT_DEFAULT + NEW_LANE_DROP_H) as f32;
        assert_eq!(
            f.a.fold_bottom_at(&f.p, &f.v, 100.0, bottom - 3.0),
            Some(f.cg)
        );
        assert_eq!(
            f.a.fold_bottom_at(&f.p, &f.v, 100.0, bottom - 10.0),
            None,
            "above the grip"
        );
        assert_eq!(
            f.a.fold_bottom_at(&f.p, &f.v, 20.0, bottom - 3.0),
            None,
            "left of the region"
        );
        let mut r = FoldResize::press(&f.a, f.cg, false, bottom - 3.0);
        r.drag_to(&mut f.a, &f.v, bottom + 17.0);
        assert_eq!(r.now, TAKE_ROW_HEIGHT_DEFAULT + 20);
        assert_eq!(
            f.a.lanes()[0].height,
            lane.height + 2 * 20,
            "both rows taller at once"
        );
        r.drag_to(&mut f.a, &f.v, bottom + 500.0);
        assert_eq!(r.now, 160, "clamped");
        r.drag_to(&mut f.a, &f.v, bottom + 17.0);
        assert_eq!(r.release(&mut f.p), None, "one fold: no new default");
        assert_eq!(
            f.p.graph()
                .get_box(f.cg)
                .unwrap()
                .get(key::TAKE_ROW_H)
                .to_int(),
            TAKE_ROW_HEIGHT_DEFAULT + 20
        );
        let mut all = FoldResize::press(&f.a, f.cg, true, 0.0);
        all.drag_to(&mut f.a, &f.v, -10.0);
        assert_eq!(
            all.release(&mut f.p),
            Some(TAKE_ROW_HEIGHT_DEFAULT + 10),
            "⌘: the default too"
        );
    }
}

mod dropdown {
    use super::*;
    use zonus_app_core::comp_menus::{self as cm, CompMenuOutcome as O, CompMenuTarget as T};

    #[test]
    fn the_compact_switcher_picks_a_comp_and_acts_on_the_active_one() {
        let mut f = fx();
        f.p.duplicate_comp(f.cg, 0, "");
        f.p.duplicate_comp(f.cg, 0, "");
        f.p.set_active_comp(f.cg, 0);
        let target = T::Dropdown { comp: f.cg };
        let rows = cm::comp_menu(&f.p, target);
        assert_eq!(
            rows[1],
            zonus_app_core::menu_rows::MenuRow::Item {
                id: cm::DROPDOWN_PICK + 1,
                label: "Comp B".into(),
                enabled: true,
                checked: Some(false),
                decor: None,
            }
        );
        assert_eq!(
            cm::perform(&mut f.p, target, cm::DROPDOWN_PICK + 2),
            O::Edited
        );
        assert_eq!(f.p.active_comp(f.cg), 2);
        assert_eq!(cm::perform(&mut f.p, target, cm::CHIP_DELETE), O::Edited);
        assert_eq!(f.p.comps(f.cg).len(), 2, "the active one deleted");
        assert_eq!(cm::perform(&mut f.p, target, cm::CHIP_RENAME), O::Rename);
    }
}

mod slide_away {
    use super::*;
    use zonus_app_core::take_edit::{SlideTarget, TakeEdit, TakeEditKind};
    use zonus_box::Uuid;

    #[test]
    fn a_take_slid_onto_another_tracks_lane_lands_there_as_a_clip() {
        let mut f = fx();
        let dest = f.p.add_track("Dest", Uuid::nil());
        f.p.set_comp_expanded(f.cg, true);
        f.a.refresh(&f.p, &f.v);
        let (vox, dl) = (f.a.lanes()[0], f.a.lanes()[1]);
        let row_h = TAKE_ROW_HEIGHT_DEFAULT;
        // Take B on row 1 starts at 2 s, x 112; grabbed with ⌥ in its body.
        let y = (vox.top + vox.base + row_h + row_h / 2) as f32;
        let hit =
            f.a.take_edit_at(&f.p, &f.v, 140.0, y, true)
                .expect("take B");
        assert_eq!((hit.take, hit.kind), (f.take_b, Some(TakeEditKind::Slide)));
        let mut v = ViewState::default();
        v.set_meter_map(f.p.meter_map());
        v.set_snap_enabled(false);
        let mut e = TakeEdit::press(&f.a, &f.p, hit, 140.0).unwrap();
        // A second later, down on Dest's own lane.
        e.drag_to(&f.a, &f.p, &v, 196.0, (dl.top + 10) as f32, false, None);
        assert_eq!(e.away, Some(SlideTarget::Track(dest)));
        assert!(e.release(&mut f.p));
        let clips = f.p.clip_ids(dest);
        assert_eq!(clips.len(), 1, "a clip on Dest");
        let b = f.p.graph().get_box(clips[0]).unwrap();
        let tc = f.p.time_conv();
        assert_eq!(zonus_model::boxtime::start(b, &tc), 3 * SR);
        assert_eq!(f.p.take_ids(f.cg), [f.take_a], "out of the comp");
    }
}
