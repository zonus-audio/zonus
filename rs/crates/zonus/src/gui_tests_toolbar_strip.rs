//! A toolbar edited on its strip in the main window (lane I, the C++ `ToolbarStripEditing`): the
//! item menu by a right press, its edits at the pointer, Customize Toolbar..., and items dragged
//! with ⌘ (moved) and ⌘⌥ (copied) between the strips.

use super::*;
use zonus_app_core::command_surface_defaults::TRANSPORT_TOOLBAR_ID;
use zonus_app_core::command_surfaces::{CommandItem, DisplayMode, MAIN_TOOLBAR_ID};
use zonus_app_core::dock_layout::toolbar_panel_id;
use zonus_ui::{Point, PointerButton, Rect};

/// The buttons on toolbar `id`'s strip, in order: label and bounds.
fn strip_buttons(f: &mut Fixture, id: &str) -> Vec<(String, Rect)> {
    let strip = f.h.ui.dock_panel(&toolbar_panel_id(id)).unwrap();
    let mut b: Vec<(String, Rect)> =
        f.h.access()
            .all(Role::Button)
            .into_iter()
            .filter(|n| f.h.ui.parent(n.widget()) == Some(strip))
            .filter_map(|n| Some((n.label()?.to_owned(), n.bounds?)))
            .collect();
    b.sort_by(|x, y| x.1.x.total_cmp(&y.1.x));
    b
}

fn items(f: &Fixture, id: &str) -> Vec<CommandItem> {
    f.app.model.toolbar(id).unwrap().items.clone()
}

/// The left quarter of `r`: a press there puts a new item before it.
fn left_of(r: Rect) -> Point {
    Point::new(r.x + r.w / 4.0, r.y + r.h / 2.0)
}

fn mid(r: Rect) -> Point {
    Point::new(r.x + r.w / 2.0, r.y + r.h / 2.0)
}

/// A menu's rows: plain items and the ones that tick.
fn menu_rows(f: &mut Fixture) -> Vec<(String, Point)> {
    let rows = [Role::MenuItem, Role::MenuItemCheckBox, Role::MenuItemRadio];
    f.h.access()
        .nodes()
        .into_iter()
        .filter(|n| rows.contains(&n.role()))
        .filter_map(|n| Some((n.label()?.to_owned(), n.centre())))
        .collect()
}

fn menu_labels(f: &mut Fixture) -> Vec<String> {
    menu_rows(f).into_iter().map(|(l, _)| l).collect()
}

fn choose(f: &mut Fixture, label: &str) {
    let rows = menu_rows(f);
    let (_, at) = rows
        .iter()
        .rfind(|(l, _)| l == label)
        .unwrap_or_else(|| panic!("no {label:?} in the menu"));
    f.h.click(*at);
    f.deliver();
}

#[test]
fn a_right_press_on_a_toolbar_opens_its_menu_and_edits_it_there() {
    let mut f = Fixture::new();
    let main = f.app.views[0].0;
    f.h.set_window(main);
    f.h.frame();
    let before = items(&f, MAIN_TOOLBAR_ID);
    let buttons = strip_buttons(&mut f, MAIN_TOOLBAR_ID);
    let (label, r) = buttons[1].clone();
    // The second button is the second command among the items.
    let at = (before.iter().enumerate())
        .filter(|(_, i)| matches!(i, CommandItem::Command(_)))
        .nth(1)
        .unwrap()
        .0;
    println!("{label:?} at item {at}");

    f.h.right_click(left_of(r));
    f.deliver();
    let menu = menu_labels(&mut f);
    println!("menu {menu:?}");
    for want in [
        "Add Command",
        "Add Widget",
        "Add Separator",
        "Add Flexible Space",
        "Remove from Toolbar",
        "Icon + Text",
        "Icon",
        "Text",
        "Customize Toolbar\u{2026}",
    ] {
        assert!(menu.iter().any(|l| l == want), "{want:?} in the menu");
    }
    choose(&mut f, "Add Separator");
    let after = items(&f, MAIN_TOOLBAR_ID);
    assert_eq!(after.len(), before.len() + 1);
    assert_eq!(after[at], CommandItem::Separator, "before the item pressed");

    // The button moved right by the separator; it is removed from its own menu.
    let r = strip_buttons(&mut f, MAIN_TOOLBAR_ID)
        .into_iter()
        .find(|(l, _)| *l == label)
        .unwrap()
        .1;
    f.h.right_click(left_of(r));
    f.deliver();
    choose(&mut f, "Remove from Toolbar");
    let after = items(&f, MAIN_TOOLBAR_ID);
    let labels: Vec<String> = strip_buttons(&mut f, MAIN_TOOLBAR_ID)
        .into_iter()
        .map(|(l, _)| l)
        .collect();
    println!("strip {labels:?}");
    assert_eq!(after.len(), before.len());
    assert!(!labels.contains(&label), "{label:?} gone from the strip");

    f.h.right_click(left_of(r));
    f.deliver();
    choose(&mut f, "Text");
    let mode = f.app.model.toolbar(MAIN_TOOLBAR_ID).unwrap().display_mode;
    assert_eq!(mode, DisplayMode::Text);
    snapshot_window_into(&mut f, main, "ZONUS_SETTINGS_SNAPSHOT", "-strip-text");

    // Customize Toolbar... on the transport: Settings, its Toolbar tab, on the transport.
    let t = strip_buttons(&mut f, TRANSPORT_TOOLBAR_ID)[0].1;
    f.h.right_click(left_of(t));
    f.deliver();
    snapshot_window_into(&mut f, main, "ZONUS_SETTINGS_SNAPSHOT", "-strip-menu");
    choose(&mut f, "Customize Toolbar\u{2026}");
    assert!(f.app.settings_ui.window().is_some(), "Settings opened");
    let v = f.app.toolbar_shown();
    assert_eq!(v.names[v.selected], "Transport");
    let win = f.app.settings_ui.window().unwrap();
    f.h.set_window(win);
    f.h.frame();
    let toolbar_tab =
        f.h.access()
            .find(Role::Tab, Some("Toolbar"))
            .is_some_and(|n| n.node.is_selected() == Some(true));
    assert!(toolbar_tab, "on the Toolbar tab");
}

#[test]
fn an_item_dragged_with_command_moves_and_with_option_too_is_copied() {
    let mut f = Fixture::new();
    let main = f.app.views[0].0;
    f.h.set_window(main);
    f.h.frame();
    let (transport0, main0) = (items(&f, TRANSPORT_TOOLBAR_ID), items(&f, MAIN_TOOLBAR_ID));
    let (label, from) = strip_buttons(&mut f, TRANSPORT_TOOLBAR_ID)[0].clone();
    let to = strip_buttons(&mut f, MAIN_TOOLBAR_ID)[0].1;
    let command = zonus_ui::Modifiers {
        meta: cfg!(target_os = "macos"),
        ctrl: !cfg!(target_os = "macos"),
        ..Default::default()
    };

    // A plain drag does nothing to the toolbars.
    f.h.drag(mid(from), left_of(to), 6);
    f.deliver();
    assert_eq!(items(&f, TRANSPORT_TOOLBAR_ID), transport0);

    // Dropped outside every toolbar: nothing changes.
    f.h.hold(command);
    f.h.drag(mid(from), Point::new(400.0, 300.0), 6);
    f.h.release_modifiers();
    f.deliver();
    assert_eq!(items(&f, TRANSPORT_TOOLBAR_ID), transport0);
    assert_eq!(items(&f, MAIN_TOOLBAR_ID), main0);

    f.h.hold(command);
    f.h.move_to(mid(from));
    f.h.press(PointerButton::Primary, mid(from));
    for i in 1..=6 {
        let t = i as f32 / 6.0;
        let (a, b) = (mid(from), left_of(to));
        f.h.move_to(Point::new(a.x + (b.x - a.x) * t, a.y + (b.y - a.y) * t));
    }
    snapshot_window_into(&mut f, main, "ZONUS_SETTINGS_SNAPSHOT", "-strip-drag");
    f.h.release(PointerButton::Primary, left_of(to));
    f.h.release_modifiers();
    f.deliver();
    let (t1, m1) = (items(&f, TRANSPORT_TOOLBAR_ID), items(&f, MAIN_TOOLBAR_ID));
    println!(
        "moved {label:?}: transport {} -> {}, main {} -> {}",
        transport0.len(),
        t1.len(),
        main0.len(),
        m1.len()
    );
    assert_eq!(t1.len(), transport0.len() - 1, "moved off the transport");
    assert_eq!(m1[0], transport0[0], "onto Main, before its first item");
    let on_main = strip_buttons(&mut f, MAIN_TOOLBAR_ID);
    assert_eq!(on_main[0].0, label, "the strip shows it at once");

    // ⌘⌥: copied back, Main keeps it.
    let from = on_main[0].1;
    let to = strip_buttons(&mut f, TRANSPORT_TOOLBAR_ID)[0].1;
    f.h.hold(zonus_ui::Modifiers {
        alt: true,
        ..command
    });
    f.h.drag(mid(from), left_of(to), 6);
    f.h.release_modifiers();
    f.deliver();
    assert_eq!(
        items(&f, TRANSPORT_TOOLBAR_ID),
        transport0,
        "back where it was"
    );
    assert_eq!(items(&f, MAIN_TOOLBAR_ID), m1, "and still on Main");
}

/// A toolbar dropped beside a pane stands up (C++ `ToolbarStrip::isVertical`): as wide as it is
/// thick, its buttons squares of icons stacked down it, their names still there for assistive
/// technology; dragged back over the panes it is a row of icons and names again.
#[test]
fn a_toolbar_beside_a_pane_stands_and_shows_icons_only() {
    let mut f = Fixture::new();
    let drag = |f: &mut Fixture, from: zonus_ui::Point, to: zonus_ui::Point| {
        f.h.press(zonus_ui::PointerButton::Primary, from);
        for k in 1..=8 {
            let t = k as f32 / 8.0;
            f.h.move_to(zonus_ui::Point::new(
                from.x + (to.x - from.x) * t,
                from.y + (to.y - from.y) * t,
            ));
        }
        f.h.release(zonus_ui::PointerButton::Primary, to);
        f.deliver();
    };
    let grip = f.h.access().get(Role::Splitter, Some("Move Main")).centre();
    let arr =
        f.h.ui
            .rect(
                f.h.ui
                    .dock_panel(zonus_app_core::dock_layout::ARRANGEMENT)
                    .unwrap(),
            )
            .unwrap();
    drag(
        &mut f,
        grip,
        zonus_ui::Point::new(arr.x + 60.0, arr.y + arr.h / 2.0),
    );
    f.h.frame();
    let main = f.h.ui.dock_panel("toolbar:main").unwrap();
    let r = f.h.ui.rect(main).unwrap();
    assert!(r.h > r.w && r.w == 28.0, "standing, 28 px wide: {r:?}");
    let squares = (f.h.ui.children(main).iter())
        .filter_map(|&c| f.h.ui.rect(c))
        .filter(|c| c.w == c.h && c.w == 22.0)
        .count();
    assert!(squares >= 5, "its buttons are 22 px squares: {squares}");
    assert!(
        f.h.access().find(Role::Button, Some("Undo")).is_some(),
        "the names are still there for assistive technology"
    );
    let win = f.h.window;
    super::fx::snapshot_window_if_asked(&mut f, win, "-standing-toolbar");

    // Back over the panes, along the top: a row again.
    let grip = f.h.access().get(Role::Splitter, Some("Move Main")).centre();
    let top =
        f.h.ui
            .rect(
                f.h.ui
                    .dock_panel(zonus_app_core::dock_layout::ARRANGEMENT)
                    .unwrap(),
            )
            .unwrap();
    drag(
        &mut f,
        grip,
        zonus_ui::Point::new(top.x + top.w / 2.0, top.y + 8.0),
    );
    f.h.frame();
    let r =
        f.h.ui
            .rect(f.h.ui.dock_panel("toolbar:main").unwrap())
            .unwrap();
    assert!(r.w > r.h && r.h == 28.0, "a row again: {r:?}");
}
