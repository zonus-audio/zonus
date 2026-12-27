//! The point-lane gestures (the C++ `Tests_PointLane`): shift is the tool and is taken first.

use zonus_app_core::point_lane::*;

fn mods(shift: bool, command: bool, popup: bool) -> ClickMods {
    ClickMods {
        point_tool: shift,
        select_toggle: command,
        free_place: command,
        toggle_shape: false,
        popup,
    }
}

#[test]
fn shift_is_the_tool_and_is_taken_first() {
    let shift = mods(true, false, false);
    assert_eq!(
        classify_click(None, shift, 0, false, false).action,
        Action::AddPoint
    );
    assert_eq!(
        classify_click(Some(3), shift, 0, false, false).action,
        Action::RemovePoint
    );
    let o = classify_click(Some(3), shift, 4, true, false);
    assert!(o.action == Action::RemovePoint && !o.toggle_selection && !o.replace_selection);
    assert_eq!(
        classify_click(None, mods(true, true, false), 0, false, false).action,
        Action::AddPoint
    );

    assert_eq!(
        classify_click(Some(0), shift, 0, false, true).action,
        Action::None,
        "the anchor stays"
    );
    assert_eq!(
        classify_click(Some(0), shift, 0, false, false).action,
        Action::RemovePoint
    );
}

#[test]
fn the_menu_knows_a_point_from_a_group() {
    let menu = mods(false, false, true);
    assert_eq!(
        classify_click(None, menu, 0, false, false).action,
        Action::BulkMenu
    );
    let lone = classify_click(Some(2), menu, 1, true, false);
    assert!(lone.action == Action::PointMenu && lone.select_before_menu);
    assert_eq!(
        classify_click(Some(2), menu, 4, true, false).action,
        Action::BulkMenu
    );
    assert_eq!(
        classify_click(Some(2), menu, 4, false, false).action,
        Action::PointMenu
    );
    // ⇧ with the menu button is the menu, not the tool.
    assert_eq!(
        classify_click(None, mods(true, false, true), 0, false, false).action,
        Action::BulkMenu
    );
}

#[test]
fn selecting_toggling_dragging() {
    let (plain, cmd) = (ClickMods::default(), mods(false, true, false));
    let fresh = classify_click(Some(5), plain, 3, false, false);
    assert!(fresh.action == Action::Drag && fresh.replace_selection && !fresh.toggle_selection);
    let in_sel = classify_click(Some(5), plain, 3, true, false);
    assert!(in_sel.action == Action::Drag && !in_sel.replace_selection);
    let toggle = classify_click(Some(5), cmd, 3, true, false);
    assert!(toggle.action == Action::Drag && toggle.toggle_selection);
    let band = classify_click(None, cmd, 2, false, false);
    assert!(band.action == Action::Marquee && band.marquee_adds);
    assert!(!classify_click(None, plain, 2, false, false).marquee_adds);

    let sel = [1, 4, 7];
    assert_eq!(drag_set(Some(4), &sel), sel);
    assert_eq!(drag_set(Some(9), &sel), [9]);
    assert_eq!(drag_set(Some(2), &[2]), [2]);
    assert!(drag_set(None, &sel).is_empty());
}

#[test]
fn the_rubber_band_recomputes_and_the_bulk_verbs() {
    let pos = [
        Pt { x: 10, y: 10 },
        Pt { x: 50, y: 20 },
        Pt { x: 90, y: 30 },
        Pt { x: 130, y: 40 },
    ];
    let (origin, far) = (Pt { x: 0, y: 0 }, Pt { x: 100, y: 100 });
    assert_eq!(enclosed_by(origin, far, &pos), [0, 1, 2]);
    assert_eq!(enclosed_by(far, origin, &pos), [0, 1, 2]);
    assert!(enclosed_by(Pt { x: 200, y: 0 }, Pt { x: 300, y: 100 }, &pos).is_empty());

    assert_eq!(marquee_selection(&[3], &[0, 1], true), [3, 0, 1]);
    assert_eq!(marquee_selection(&[3], &[0], true), [3, 0]);
    assert_eq!(marquee_selection(&[3], &[0, 1], false), [0, 1]);
    assert!(marquee_selection(&[3], &[], false).is_empty());

    assert_eq!(all_points(3), [0, 1, 2]);
    assert!(all_points(0).is_empty());
    assert_eq!(inverted(&[1], 4), [0, 2, 3]);
    assert_eq!(inverted(&[], 2), [0, 1]);
    assert!(inverted(&[0, 1], 2).is_empty());
    assert_eq!(from_index(2, 5, true), [2, 3, 4]);
    assert_eq!(from_index(2, 5, false), [0, 1]);
    assert_eq!(toggled(&[1, 2], 2), [1]);
    assert_eq!(toggled(&[1], 2), [1, 2]);
}
