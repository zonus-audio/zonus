//! A floating window (C++ `DockManager`): closing one that holds several panels asks first, naming
//! them, and Cancel leaves it as it was; where it was moved to is kept in the layout and in
//! `ui.json`, so the next start opens it there.

use super::*;
use zonus_app_core::dock_layout::DockLayout;
use zonus_app_core::dock_manager::DropZone;
use zonus_app_core::ui_settings::UiSettings;
use zonus_ui::Rect;
use zonus_ui_winit::WindowFrame;

/// The Routing panel floated into window "float-test", the Mixer tabbed beside it there.
fn two_panels_floating(f: &mut Fixture) -> WindowKey {
    let layout = &mut f.app.model.layout;
    assert!(layout.toggle_panel_float(ROUTING, "float-test", [40, 50, 400, 300]));
    assert!(layout.perform_drop(MIXER, ROUTING, DropZone::Centre));
    assert_eq!(layout.panels_in_window("float-test").len(), 2);
    f.with(|a, h| a.sync_windows(h));
    (f.app.views.iter())
        .find(|(_, v)| v.window == "float-test")
        .expect("the floating window open")
        .0
}

#[test]
fn closing_a_window_of_several_panels_asks_and_cancel_keeps_it() {
    let mut f = Fixture::new();
    let float = two_panels_floating(&mut f);
    // Cancel (the second button).
    f.s.answers.push_back(Some(1));
    f.with(|a, h| a.close_requested(h, float));
    let alert = f.s.alerts.last().expect("asked");
    assert_eq!(alert.title, "Close 2 panels?");
    assert!(
        alert.text.contains("Routing") && alert.text.contains("Mixer"),
        "names them: {}",
        alert.text
    );
    assert_eq!(alert.buttons, ["Close All", "Cancel"]);
    assert_eq!(f.app.views.len(), 2, "Cancel leaves the window");
    assert!(f.app.model.layout.is_shown(ROUTING) && f.app.model.layout.is_shown(MIXER));

    // Close All.
    f.s.answers.push_back(Some(0));
    f.with(|a, h| a.close_requested(h, float));
    assert_eq!(f.s.alerts.len(), 2);
    assert_eq!(f.app.views.len(), 1, "the window is gone");
    assert!(!f.app.model.layout.is_shown(ROUTING) && !f.app.model.layout.is_shown(MIXER));
}

#[test]
fn closing_a_window_of_one_panel_does_not_ask() {
    let mut f = Fixture::new();
    assert!(
        f.app
            .model
            .layout
            .toggle_panel_float(ROUTING, "float-test", [0, 0, 400, 300])
    );
    f.with(|a, h| a.sync_windows(h));
    let float = f
        .app
        .views
        .iter()
        .find(|(_, v)| v.window == "float-test")
        .unwrap()
        .0;
    f.with(|a, h| a.close_requested(h, float));
    assert!(f.s.alerts.is_empty(), "{:?}", f.s.alerts);
    assert!(!f.app.model.layout.is_shown(ROUTING));
}

#[test]
fn a_moved_floating_window_is_kept_where_it_was_left() {
    let dir = std::env::temp_dir().join(format!("zonus-floating-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let mut f = Fixture::new();
    f.app.model.dir = Some(dir.clone());
    two_panels_floating(&mut f);
    // Moved and resized by the person: the host says where every window is now.
    f.s.frame = Some(WindowFrame {
        content: Rect::new(300.4, 220.0, 512.0, 380.6),
        maximized: false,
    });
    f.with(|a, h| a.quit(h));
    assert!(f.s.exited);
    let kept = DockLayout::from_value(&UiSettings::load(&dir).0.dock_layout);
    let w = (kept.windows.iter())
        .find(|w| w.id == "float-test")
        .expect("the window kept");
    assert_eq!(
        (w.x, w.y, w.w, w.h),
        (300, 220, 512, 381),
        "where it was left, in whole pixels"
    );
    let _ = std::fs::remove_dir_all(&dir);
}
