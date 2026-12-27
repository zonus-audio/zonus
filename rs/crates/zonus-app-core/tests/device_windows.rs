//! Device editor windows (C++ `MainComponent::openDeviceEditor`, `closeDeviceWindows`,
//! `DeviceWindow::positionNear`) and their header (C++ `DeviceEditor`'s preset row, `HostPresetBar`,
//! and its sidechain row): which windows open and close, where, and what the header offers.

use std::collections::BTreeMap;

use crate::fx_fixture::{project, registry};
use zonus_app_core::device_header::{
    HeaderPreset, PresetPick, preset_label, preset_menu, preset_pick, sidechain_label,
};
use zonus_app_core::device_windows::{
    DeviceWindows, Fit, Opened, bounds_near, device_of_panel, panel_id_for, window_id_for,
};
use zonus_app_core::dock_layout::DockLayout;
use zonus_app_core::geometry::Rect;
use zonus_app_core::menu_rows::MenuRow;
use zonus_app_core::sidechain_picks::SidechainInput;
use zonus_box::Uuid;

const SCREEN: Rect = Rect::new(0, 0, 1440, 900);

fn window_of(
    layout: &DockLayout,
    device: Uuid,
) -> Option<&zonus_app_core::dock_layout::DockWindow> {
    layout
        .windows
        .iter()
        .find(|w| w.root.contains_panel(&panel_id_for(device)))
}

#[test]
fn a_device_window_lands_beside_the_click_and_flips_at_the_screens_edge() {
    assert_eq!(
        bounds_near((100, 100), 400, 300, SCREEN),
        Rect::new(112, 112, 400, 300),
        "down and to the right of the click, clear of it"
    );
    assert_eq!(
        bounds_near((1300, 800), 400, 300, SCREEN),
        Rect::new(1300 - 12 - 400, 800 - 12 - 300, 400, 300),
        "no room: the other side, not slid back over the click"
    );
    assert_eq!(device_of_panel(&panel_id_for(Uuid::nil())), None);
    let d = Uuid::new_v4();
    assert_eq!(device_of_panel(&panel_id_for(d)), Some(d));
}

#[test]
fn a_device_window_opens_pinned_and_another_opening_closes_the_unpinned() {
    let mut p = project();
    let t = p.add_track("Vocal", Uuid::nil());
    let (a, b, c) = (
        p.add_effect(t, "compressor"),
        p.add_effect(t, "eq"),
        p.add_effect(t, "plate"),
    );
    let mut layout = DockLayout::default_layout();
    let mut w = DeviceWindows::default();
    let size = (420, 320);

    let first = w.open(&mut layout, &p, a, Some((10, 10)), size, SCREEN);
    assert!(matches!(first, Opened::Opened { .. }), "{first:?}");
    let win = window_of(&layout, a).expect("a window holds it");
    assert!(
        !win.is_main && win.always_on_top && (win.w, win.h) == size,
        "its own window, pinned above the others, at the editor's size: on top {}, {}x{}",
        win.always_on_top,
        win.w,
        win.h
    );
    assert_eq!(
        w.open(&mut layout, &p, a, None, size, SCREEN),
        Opened::AlreadyOpen(panel_id_for(a))
    );

    // Pinned as it opened, so another opening keeps it.
    let second = w.open(&mut layout, &p, b, None, size, SCREEN);
    assert_eq!(
        second,
        Opened::Opened {
            id: panel_id_for(b),
            closed: vec![]
        },
        "the pinned window stays when another opens"
    );
    assert!(w.is_open(&layout, a) && w.is_open(&layout, b));

    // The person lets a window go of its pin (the dock header's pin writes the layout window's
    // always_on_top): the next opening takes it, and the pinned one stays.
    layout
        .windows
        .iter_mut()
        .find(|w| w.root.contains_panel(&panel_id_for(a)))
        .unwrap()
        .always_on_top = false;
    let third = w.open(&mut layout, &p, c, None, size, SCREEN);
    assert_eq!(
        third,
        Opened::Opened {
            id: panel_id_for(c),
            closed: vec![a]
        }
    );
    assert!(
        !w.is_open(&layout, a) && w.is_open(&layout, b) && w.is_open(&layout, c),
        "the unpinned one went, the pinned one stays"
    );
    assert_eq!(w.owner(c), Some(t));
    assert_eq!(
        w.title(&p, &registry(), c),
        "Plate  \u{2014}  Vocal",
        "the device's name and its track's"
    );
}

#[test]
fn a_device_gone_takes_its_window_whatever_its_pin_says() {
    let mut p = project();
    let t = p.add_track("Bass", Uuid::nil());
    let a = p.add_effect(t, "compressor");
    let mut layout = DockLayout::default_layout();
    let mut w = DeviceWindows::default();
    // Pinned as every window opens pinned, and still taken with its device.
    w.open(&mut layout, &p, a, None, (300, 200), SCREEN);
    p.remove_effect(t, a);
    assert_eq!(w.prune(&mut layout, &p), vec![a]);
    assert!(
        !layout.mentions_panel(&panel_id_for(a)),
        "not kept among the closed panels either"
    );

    let b = p.add_effect(t, "eq");
    w.open(&mut layout, &p, b, None, (300, 200), SCREEN);
    layout.remove_panel(&panel_id_for(b)); // its window's ×
    assert_eq!(w.prune(&mut layout, &p), vec![b], "the dock closing it");
    assert!(!w.is_open(&layout, b));
}

fn preset(name: &str) -> HeaderPreset {
    HeaderPreset {
        name: name.into(),
        values: BTreeMap::from([("ratio".to_string(), 2.0)]),
    }
}

fn labels(rows: &[MenuRow]) -> Vec<String> {
    rows.iter()
        .map(|r| match r {
            MenuRow::Item { label, checked, .. } => {
                format!("{label}{}", if *checked == Some(true) { " *" } else { "" })
            }
            MenuRow::Header(h) => format!("[{h}]"),
            MenuRow::Separator => "-".into(),
            MenuRow::Submenu { title, rows } => format!("{title} > {}", rows.len()),
        })
        .collect()
}

#[test]
fn the_preset_row_offers_built_in_and_user_presets_save_and_delete() {
    let factory = vec![preset("Gentle Glue"), preset("Punch")];
    let user = vec![preset("Mine")];
    let rows = preset_menu(&factory, &user, "Punch");
    assert_eq!(
        labels(&rows),
        [
            "[Built-in]",
            "Gentle Glue",
            "Punch *",
            "[User]",
            "Mine",
            "-",
            "Save current settings",
            "Delete user preset > 1"
        ]
    );
    let id = |label: &str| {
        rows.iter()
            .find_map(|r| match r {
                MenuRow::Item { id, label: l, .. } if l == label => Some(*id),
                _ => None,
            })
            .unwrap()
    };
    assert_eq!(
        preset_pick(id("Punch"), &factory, &user),
        Some(PresetPick::Apply(preset("Punch")))
    );
    assert_eq!(
        preset_pick(id("Mine"), &factory, &user),
        Some(PresetPick::Apply(preset("Mine")))
    );
    assert_eq!(
        preset_pick(id("Save current settings"), &factory, &user),
        Some(PresetPick::Save)
    );
    let delete = match rows.last() {
        Some(MenuRow::Submenu { rows, .. }) => match &rows[0] {
            MenuRow::Item { id, .. } => *id,
            _ => panic!(),
        },
        _ => panic!("the delete submenu"),
    };
    assert_eq!(
        preset_pick(delete, &factory, &user),
        Some(PresetPick::Delete("Mine".into()))
    );
    let none = preset_menu(&factory, &[], "");
    assert!(
        !labels(&none)
            .iter()
            .any(|l| l.starts_with("[User]") || l.starts_with("Delete")),
        "no user presets: no User section and nothing to delete"
    );
    assert_eq!(preset_label("", &factory, &user), "- Presets -");
    assert_eq!(preset_label("Punch", &factory, &user), "Punch");
    assert_eq!(
        preset_label("Not listed", &factory, &user),
        "- Presets -",
        "a name the device does not list is not shown as one of its presets"
    );
}

#[test]
fn the_sidechain_row_says_what_feeds_the_device() {
    let mut p = project();
    let owner = p.add_track("Bass", Uuid::nil());
    let kick = p.add_track("Kick", Uuid::nil());
    let comp = p.add_effect(owner, "compressor");
    // Not listening: nothing routed in is no fault.
    let one = vec![SidechainInput {
        name: String::new(),
        in_use: false,
    }];
    assert_eq!(
        sidechain_label(&p, comp, &one),
        Some("Sidechain: None".into())
    );
    p.set_device_sidechain_source(comp, 0, kick, 1);
    assert_eq!(
        sidechain_label(&p, comp, &one),
        Some("Sidechain: Kick".into())
    );
    let two = vec![one[0].clone(), one[0].clone()];
    assert_eq!(
        sidechain_label(&p, comp, &two),
        Some("Sidechain (2 inputs)".into())
    );
    assert_eq!(
        sidechain_label(&p, comp, &[]),
        None,
        "no sidechain input: no row"
    );
    // Listening, with nothing routed in: said, as C++ did.
    let listening = vec![SidechainInput {
        name: String::new(),
        in_use: true,
    }];
    p.set_device_sidechain_source(comp, 0, Uuid::nil(), 0);
    assert_eq!(
        sidechain_label(&p, comp, &listening),
        Some("Sidechain: none!".into())
    );
    p.set_device_sidechain_source(comp, 0, kick, 1);
    assert_eq!(
        sidechain_label(&p, comp, &listening),
        Some("Sidechain: Kick".into()),
        "fed: no warning"
    );
}

/// An editor that keeps its own size (a fixed-size plug-in, or one that rounds the request) gets a
/// window that fits it: the window's chrome around the editor's place stays, the place becomes the
/// editor's size. C++ sized the window from the editor the same way (`DeviceWindow::Content`).
#[test]
fn a_window_fits_the_size_its_editor_took() {
    let mut p = project();
    let t = p.add_track("Bus", Uuid::nil());
    let eq = p.add_effect(t, "eq");
    let mut layout = DockLayout::default_layout();
    let mut w = DeviceWindows::default();
    // Opened at what the editor said before it existed (640 x 480, plus a guessed header).
    w.open(&mut layout, &p, eq, None, (640, 514), SCREEN);
    // The editor's place came out at 632 x 434.5 inside it; the editor took 580 x 330.
    let fitted = w.fit_to_editor(&mut layout, eq, (632.0, 434.5), (580, 330), Fit::First);
    assert_eq!(
        fitted,
        Some((588, 410)),
        "the chrome kept, the place the editor's: 640 - 632 + 580, 514 - 434.5 + 330 rounded up"
    );
    let win = window_of(&layout, eq).unwrap();
    assert_eq!(
        (win.w, win.h, win.id.as_str()),
        (588, 410, window_id_for(eq).as_str()),
        "the layout window follows, so a save keeps it"
    );
    assert_eq!(
        w.fit_to_editor(&mut layout, eq, (580.0, 330.0), (580, 330), Fit::Fixed),
        None,
        "already fitting: nothing to do"
    );
    assert_eq!(
        w.fit_to_editor(
            &mut layout,
            Uuid::new_v4(),
            (10.0, 10.0),
            (5, 5),
            Fit::Fixed
        ),
        None,
        "no such window"
    );
    // A person dragging the edge of a resizable editor's window below the editor's minimum: the
    // window is theirs, not pulled back to the editor -- that fought the drag on every step.
    assert_eq!(
        w.fit_to_editor(&mut layout, eq, (294.0, 212.5), (580, 330), Fit::Resizable),
        None,
        "a resizable editor's window is fitted once, when it opens"
    );
    let win = window_of(&layout, eq).unwrap();
    assert_eq!((win.w, win.h), (588, 410), "the layout left as it was");
    assert_eq!(
        w.fit_to_editor(&mut layout, eq, (294.0, 212.5), (580, 330), Fit::Fixed),
        Some((874, 528)),
        "a fixed editor's window always fits it: 588 - 294 + 580, 410 - 212.5 + 330 rounded up"
    );
}

/// With no click to stand beside, a device's window opens centred on the screen (C++
/// `centreWithSize`); with one, beside it (`positionNear`).
#[test]
fn a_window_without_a_click_is_centred_and_one_with_a_click_stands_beside_it() {
    let mut p = project();
    let t = p.add_track("Bus", Uuid::nil());
    let eq = p.add_effect(t, "eq");
    let comp = p.add_effect(t, "compressor");
    let mut layout = DockLayout::default_layout();
    let mut w = DeviceWindows::default();
    let screen = Rect::new(0, 0, 1600, 1000);
    w.open(&mut layout, &p, eq, None, (400, 300), screen);
    let at = |layout: &DockLayout, d| {
        let id = zonus_app_core::device_windows::window_id_for(d);
        let win = layout.windows.iter().find(|x| x.id == id).unwrap();
        (win.x, win.y)
    };
    assert_eq!(at(&layout, eq), (600, 350), "centred");
    w.open(&mut layout, &p, comp, Some((100, 100)), (400, 300), screen);
    let (x, y) = at(&layout, comp);
    assert!(x > 100 && y > 100, "down and right of the click: {x}, {y}");
}

#[test]
fn an_editor_that_will_not_shrink_to_its_place_overflows_it() {
    use zonus_app_core::device_windows::editor_overflows;
    assert!(
        !editor_overflows(true, true, (600, 400), (300.0, 200.0)),
        "the first placement fits the window"
    );
    assert!(
        !editor_overflows(false, false, (600, 400), (300.0, 200.0)),
        "a fixed one gets its window fitted"
    );
    assert!(
        editor_overflows(false, true, (600, 400), (300.0, 200.0)),
        "below its minimum: it sticks out"
    );
    assert!(
        !editor_overflows(false, true, (300, 200), (300.0, 200.0)),
        "it fits"
    );
}
