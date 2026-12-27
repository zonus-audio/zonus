//! Where a header's controls land (`Tests_TrackSlots`): the rows that fit, the stretch cells, the
//! squeeze of an indented lane, a refused slot keeping its row, and which slots a track shows.

use zonus_app_core::track_layout::DEFAULT_TRACK_HEIGHT;
use zonus_app_core::track_slots::*;
use zonus_model::project::TrackCaps;

fn lane(h: i32) -> Rect {
    Rect {
        x: 14,
        y: 0,
        w: 200 - 18 - 14,
        h,
    }
}

fn all(_: Slot) -> bool {
    true
}

/// Any two laid-out rects that overlap.
fn overlaps(r: &Resolved) -> Option<(Slot, Slot)> {
    for (i, a) in Slot::ALL.iter().enumerate() {
        for b in &Slot::ALL[i + 1..] {
            let (x, y) = (r.get(*a), r.get(*b));
            if !x.is_empty()
                && !y.is_empty()
                && x.x < y.right()
                && y.x < x.right()
                && x.y < y.bottom()
                && y.y < x.bottom()
            {
                return Some((*a, *b));
            }
        }
    }
    None
}

#[test]
fn rows_appear_as_the_lane_has_room_for_them() {
    let l = default_track_header();
    let full = DEFAULT_TRACK_HEIGHT;
    assert!(
        l.preferred_height() <= full,
        "every row fits the default lane: {} of {full}",
        l.preferred_height()
    );
    assert_eq!(resolve(&l, lane(full), &all).rows_shown, 3);
    let mid = resolve(&l, lane(l.height_for_rows(2)), &all);
    let tiny = resolve(&l, lane(20), &all);
    assert_eq!((mid.rows_shown, tiny.rows_shown), (2, 1));
    assert!(
        mid.get(Slot::Pan).is_empty(),
        "a row that does not fit has no rect"
    );
    let n = tiny.get(Slot::Name);
    assert_eq!(tiny.at(n.x + 2, n.y + 2), Some(Slot::Name));
    for h in [full, full + 60, l.height_for_rows(2), 40] {
        let r = resolve(&l, lane(h), &all);
        assert_eq!(overlaps(&r), None, "at height {h}");
        let lane = lane(h);
        for s in Slot::ALL {
            let q = r.get(s);
            assert!(
                q.is_empty()
                    || (q.x >= lane.x
                        && q.right() <= lane.right()
                        && q.y >= lane.y
                        && q.bottom() <= lane.bottom()),
                "{s:?} inside the lane at height {h}: {q:?}"
            );
        }
    }
}

#[test]
fn the_stretch_cells_take_what_a_wider_lane_gains_and_the_pinned_ones_stay_on_the_edge() {
    let l = default_track_header();
    let full = DEFAULT_TRACK_HEIGHT;
    let narrow = resolve(&l, lane(full), &all);
    let mut wl = lane(full);
    wl.w += 100;
    let wide = resolve(&l, wl, &all);
    assert_eq!(wide.get(Slot::Name).w, narrow.get(Slot::Name).w + 100);
    assert_eq!(wide.get(Slot::Solo).right(), wl.right());
    assert!(wide.get(Slot::Name).right() <= wide.get(Slot::Monitor).x);
    assert_eq!(wide.get(Slot::Fader).w, narrow.get(Slot::Fader).w + 100);
    assert_eq!(wide.get(Slot::Pan).x, narrow.get(Slot::Pan).x);
    assert_eq!(wide.get(Slot::Phase).right(), wl.right());

    // Two stretch cells split the leftover exactly, evenly, side by side.
    let two = Layout {
        rows: vec![Row {
            height: 24,
            cell_gap: 3,
            cells: vec![
                Cell {
                    slot: Slot::Pan,
                    width: 24,
                    stretch: false,
                },
                Cell {
                    slot: Slot::Name,
                    width: 0,
                    stretch: true,
                },
                Cell {
                    slot: Slot::Fader,
                    width: 0,
                    stretch: true,
                },
                Cell {
                    slot: Slot::Phase,
                    width: 24,
                    stretch: false,
                },
            ],
        }],
        top_margin: 10,
        bottom_margin: 6,
        row_gap: 4,
    };
    let lane = lane(full);
    let r = resolve(&two, lane, &all);
    let (a, b) = (r.get(Slot::Name), r.get(Slot::Fader));
    assert_eq!(a.w + b.w, lane.w - 24 - 24 - 9);
    assert!((a.w - b.w).abs() <= 1);
    assert_eq!(b.x, a.right() + 3);
    assert!(b.right() <= r.get(Slot::Phase).x && r.get(Slot::Phase).right() == lane.right());
    assert_eq!(overlaps(&r), None);
}

#[test]
fn an_indented_lane_squeezes_its_pads_and_none_runs_off_it() {
    let l = default_track_header();
    for indent in [0, 14, 28, 42, 63] {
        let mut n = lane(DEFAULT_TRACK_HEIGHT);
        n.x += indent;
        n.w -= indent;
        let r = resolve(&l, n, &all);
        for s in Slot::ALL {
            let q = r.get(s);
            assert!(
                q.is_empty() || (q.x >= n.x && q.right() <= n.right()),
                "{s:?} at indent {indent}: {q:?}"
            );
        }
        assert_eq!(overlaps(&r), None, "indent {indent}");
        assert!(
            r.get(Slot::Vca).w >= 1,
            "the last pad still exists at {indent}"
        );
    }
}

/// The numbers go before the fader does: the pan's by the column's width, both on a lane too
/// deeply indented to hold them.
#[test]
fn a_narrow_column_gives_up_the_numbers_and_keeps_the_fader() {
    let shown = |column: i32, indent: i32| {
        let mut n = lane(DEFAULT_TRACK_HEIGHT);
        n.x += indent;
        n.w = column - 18 - n.x;
        let r = resolve(&track_header_for(column, n.w), n, &all);
        assert_eq!(overlaps(&r), None);
        let has = |s| !r.get(s).is_empty();
        (
            has(Slot::PanValue),
            has(Slot::GainValue),
            r.get(Slot::Fader).w,
        )
    };
    let (wide, narrow) = (shown(268, 0), shown(200, 0));
    assert_eq!((wide.0, wide.1), (true, true));
    assert_eq!((narrow.0, narrow.1), (false, true));
    assert!(wide.2 >= 90 && narrow.2 >= 60, "{wide:?} {narrow:?}");
    assert_eq!((shown(200, 42).0, shown(200, 42).1), (false, false));
    for column in [200, 227, 228, 268, 480] {
        for indent in [0, 7, 14, 28] {
            assert!(
                shown(column, indent).2 >= 40,
                "{column} px, indent {indent}"
            );
        }
    }
}

#[test]
fn a_refused_slot_keeps_its_row_and_is_neither_drawn_nor_hit() {
    let l = default_track_header();
    let full = DEFAULT_TRACK_HEIGHT;
    let vca_allows = |s| matches!(s, Slot::Name | Slot::Mute | Slot::Solo | Slot::Fader);
    let vca = resolve(&l, lane(full), &vca_allows);
    let normal = resolve(&l, lane(full), &all);
    assert!(vca.get(Slot::Pan).is_empty() && vca.get(Slot::Input).is_empty());
    assert_eq!(vca.get(Slot::Fader).y, normal.get(Slot::Fader).y);
    assert_eq!(vca.get(Slot::Mute).x, normal.get(Slot::Mute).x);
    let p = normal.get(Slot::Pan);
    assert_eq!(vca.at(p.x + 2, p.y + 2), None);
    for s in Slot::ALL {
        let q = normal.get(s);
        if !q.is_empty() {
            assert_eq!(normal.at(q.x + q.w / 2, q.y + q.h / 2), Some(s));
        }
    }
    assert_eq!(normal.at(-5, -5), None);
}

#[test]
fn a_track_shows_the_slots_its_capabilities_allow() {
    let shown = |caps: TrackCaps, any_vca: bool| {
        let names = [
            "name", "I", "R", "M", "S", "FX", "S/R", "IN", "OUT", "VCA", "pan", "fader", "phase",
            "pan#", "dB",
        ];
        let c = header_caps_of(&caps, any_vca);
        Slot::ALL
            .iter()
            .zip(names)
            .filter(|(s, _)| slot_allowed(**s, &c))
            .map(|(_, n)| n)
            .collect::<Vec<_>>()
            .join(" ")
    };
    let (plain, vca, master) = (
        TrackCaps::new(false, false),
        TrackCaps::new(false, true),
        TrackCaps::new(true, false),
    );
    assert_eq!(
        shown(plain, false),
        "name I R M S FX S/R IN OUT pan fader phase pan# dB"
    );
    assert_eq!(
        shown(plain, true),
        "name I R M S FX S/R IN OUT VCA pan fader phase pan# dB"
    );
    assert_eq!(shown(vca, true), "name M S VCA fader dB");
    assert_eq!(shown(vca, false), "name M S fader dB");
    assert_eq!(shown(master, true), "name M FX fader dB");
}
