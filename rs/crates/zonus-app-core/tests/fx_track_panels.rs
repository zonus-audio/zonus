//! Per-track FX panels (C++ `MainComponent::showFxForTrack`, `removeFxPanelFor`, `dropOwnFxPanel`,
//! `layoutForSaving`, `DockManager::boundsBeside`): the FX pad toggles a floating, pinned panel for
//! its track beside the pad; the dock closing it is the same as toggling it off; a saved layout
//! never holds one.

use crate::fx_fixture;

use fx_fixture::project;
use zonus_app_core::dock_layout::DockLayout;
use zonus_app_core::fx_track_panels::{
    FxTrackPanels, PANEL_PREFIX, Toggled, bounds_beside, panel_id_for, track_of_panel,
};
use zonus_app_core::geometry::Rect;
use zonus_box::Uuid;

const SCREEN: Rect = Rect::new(0, 0, 1440, 900);

#[test]
fn a_panel_id_names_its_track_and_back() {
    let t = Uuid::new_v4();
    let id = panel_id_for(t);
    assert!(id.starts_with(PANEL_PREFIX), "{id}");
    assert_eq!(track_of_panel(&id), Some(t));
    assert_eq!(track_of_panel("fx"), None, "the docked FX panel is not one");
    assert_eq!(track_of_panel("fx:not-a-uuid"), None);
}

#[test]
fn the_window_opens_beside_the_pad_and_on_its_left_at_the_screens_edge() {
    let pad = Rect::new(100, 200, 40, 16);
    assert_eq!(
        bounds_beside(pad, 340, 520, SCREEN),
        Rect::new(148, 200, 340, 520)
    );
    let near_edge = Rect::new(1300, 200, 40, 16);
    assert_eq!(
        bounds_beside(near_edge, 340, 520, SCREEN),
        Rect::new(1300 - 340 - 8, 200, 340, 520),
        "no room on the right: the left"
    );
    let low = Rect::new(100, 800, 40, 16);
    assert_eq!(
        bounds_beside(low, 340, 520, SCREEN).bottom(),
        900,
        "kept on the screen"
    );
}

#[test]
fn the_pad_toggles_a_pinned_floating_panel_per_track() {
    let mut p = project();
    let a = p.add_track("Vocal", Uuid::nil());
    let b = p.add_track("Bass", Uuid::nil());
    let mut layout = DockLayout::default_layout();
    let mut panels = FxTrackPanels::default();
    let pad = Rect::new(100, 200, 40, 16);

    let opened = panels.toggle(&mut layout, &p, a, pad, SCREEN);
    let id = panel_id_for(a);
    assert_eq!(opened, Toggled::Opened(id.clone()));
    let w = layout
        .windows
        .iter()
        .find(|w| w.root.contains_panel(&id))
        .expect("a window holds it");
    assert!(
        !w.is_main && w.always_on_top && (w.x, w.y, w.w, w.h) == (148, 200, 340, 520),
        "floating, pinned, beside the pad: {} {} {}x{} on top {}",
        w.x,
        w.y,
        w.w,
        w.h,
        w.always_on_top
    );
    assert!(panels.is_open(&layout, a) && !panels.is_open(&layout, b));
    assert_eq!(panels.title(&p, a), "FX  -  Vocal");
    assert_eq!(
        panels.panel(a).map(|x| x.track()),
        Some(a),
        "its panel shows its own track"
    );

    panels.toggle(&mut layout, &p, b, pad, SCREEN);
    assert!(
        panels.is_open(&layout, a) && panels.is_open(&layout, b),
        "one per track"
    );

    let closed = panels.toggle(&mut layout, &p, a, pad, SCREEN);
    assert_eq!(closed, Toggled::Closed(id.clone()));
    assert!(!panels.is_open(&layout, a) && !layout.mentions_panel(&id));
    assert!(
        !layout.closed_panels.contains(&id),
        "a per-track panel is not kept to reopen: it is a thing you opened"
    );
}

#[test]
fn the_dock_closing_it_is_the_same_as_toggling_it_off() {
    let mut p = project();
    let a = p.add_track("Keys", Uuid::nil());
    let mut layout = DockLayout::default_layout();
    let mut panels = FxTrackPanels::default();
    panels.toggle(&mut layout, &p, a, Rect::new(0, 0, 10, 10), SCREEN);
    layout.remove_panel(&panel_id_for(a)); // its window's ×
    assert_eq!(
        panels.prune(&mut layout, &p),
        vec![a],
        "dropped as the dock closed it"
    );
    assert!(!panels.is_open(&layout, a));
    assert!(!layout.closed_panels.contains(&panel_id_for(a)));

    // A track deleted while its panel is open takes the panel with it.
    panels.toggle(&mut layout, &p, a, Rect::new(0, 0, 10, 10), SCREEN);
    p.remove_track(a);
    assert_eq!(panels.prune(&mut layout, &p), vec![a]);
    assert!(!layout.mentions_panel(&panel_id_for(a)));
}

#[test]
fn a_saved_layout_never_holds_a_per_track_panel() {
    let mut p = project();
    let a = p.add_track("Pad", Uuid::nil());
    let mut layout = DockLayout::default_layout();
    let mut panels = FxTrackPanels::default();
    panels.toggle(&mut layout, &p, a, Rect::new(0, 0, 10, 10), SCREEN);
    let saved = FxTrackPanels::layout_for_saving(&layout);
    assert!(!saved.mentions_panel(&panel_id_for(a)));
    assert!(
        saved
            .closed_panels
            .iter()
            .all(|c| !c.starts_with(PANEL_PREFIX)),
        "nor files one under the closed panels, which would bring it back on load"
    );
    assert!(
        layout.mentions_panel(&panel_id_for(a)),
        "the live layout keeps it"
    );
}
