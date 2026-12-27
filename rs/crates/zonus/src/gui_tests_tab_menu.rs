//! A secondary click on a panel's tab (C++ `DockAreaComponent::showTabMenu`): Move to new window,
//! Move to main window and, for a closable panel, Close. Driven as a person drives it: the right
//! click on the real tab, the menu read from the accessibility tree, the item clicked.

use super::*;
use zonus_app_core::dock_layout::{DockLayout, MAIN_TOOLBAR, toolbar_panel_id};
use zonus_ui::{DockAction, Rect};
use zonus_ui_winit::WindowFrame;

/// Every window of the layout: its id, place and panels, in one line each.
fn describe(layout: &DockLayout) -> String {
    let mut lines = Vec::new();
    for w in &layout.windows {
        let mut panels = Vec::new();
        w.root.collect_panels(&mut panels);
        lines.push(format!(
            "{} main={} at ({},{}) {}x{} panels={panels:?}",
            w.id, w.is_main, w.x, w.y, w.w, w.h
        ));
    }
    format!("{}; closed={:?}", lines.join(" | "), layout.closed_panels)
}

/// The tab of `panel` in the dock of the window `view`, right-clicked, and the menu it opened as
/// (label, enabled).
fn right_click_tab(f: &mut Fixture, view: usize, panel: &str) -> Vec<(String, bool)> {
    let (win, dock) = (f.app.views[view].0, f.app.views[view].1.dock);
    f.h.set_window(win);
    let titles = menu_items(f);
    let tab =
        f.h.ui
            .dock_tab_rect(dock, panel)
            .unwrap_or_else(|| panic!("a tab for {panel}"));
    f.h.right_click(zonus_ui::Point::new(
        tab.x + tab.w / 2.0,
        tab.y + tab.h / 2.0,
    ));
    f.deliver();
    menu_opened(f, panel, &titles)
}

/// The menu items on screen (label, enabled): the menu bar's titles are items too.
fn menu_items(f: &mut Fixture) -> Vec<(String, bool)> {
    (f.h.access().all(Role::MenuItem).into_iter())
        .map(|n| {
            (
                n.node.label().unwrap_or_default().to_string(),
                !n.node.is_disabled(),
            )
        })
        .collect()
}

/// What opened since `before`.
fn menu_opened(f: &mut Fixture, panel: &str, before: &[(String, bool)]) -> Vec<(String, bool)> {
    let items: Vec<_> = menu_items(f)
        .into_iter()
        .filter(|i| !before.contains(i))
        .collect();
    println!("{panel}: menu {items:?}");
    items
}

fn view_of(f: &Fixture, window: &str) -> usize {
    f.app
        .views
        .iter()
        .position(|(_, v)| v.window == window)
        .unwrap_or_else(|| panic!("a view of window {window}"))
}

fn choose(f: &mut Fixture, view: usize, label: &str) {
    f.h.set_window(f.app.views[view].0);
    f.h.click_on(Role::MenuItem, Some(label));
    f.deliver();
    f.h.set_window(f.app.views[view_of(f, "main")].0);
}

fn item(label: &str) -> (String, bool) {
    (label.to_string(), true)
}

#[test]
fn a_docked_closable_panels_tab_offers_all_three_and_each_item_acts() {
    let mut f = Fixture::new();
    let main = view_of(&f, "main");
    f.s.frame = Some(WindowFrame {
        content: Rect::new(100.0, 50.0, 1280.0, 800.0),
        maximized: false,
    });
    println!("before: {}", describe(&f.app.model.layout));
    let menu = right_click_tab(&mut f, main, MIXER);
    assert_eq!(
        menu,
        [
            item("Move to new window"),
            item("Move to main window"),
            item("Close")
        ]
    );
    assert!(f.app.model.layout.is_shown(MIXER) && !f.app.model.layout.is_floating(MIXER));

    choose(&mut f, main, "Move to new window");
    println!("moved out: {}", describe(&f.app.model.layout));
    assert!(
        f.app.model.layout.is_floating(MIXER),
        "in a window of its own"
    );
    let w = (f.app.model.layout.windows.iter())
        .find(|w| !w.is_main && w.root.contains_panel(MIXER))
        .unwrap();
    let area = f.h.ui.rect(f.app.views[main].1.dock).unwrap();
    println!("window {:?}, the main dock {area:?}", (w.x, w.y, w.w, w.h));
    assert!(
        w.x == 100 + 40 && w.y >= 50 + 40,
        "the tab group's place on the screen, 40 px right and down as C++ translates it: ({}, {})",
        w.x,
        w.y
    );

    // Floating: the same three, and Move to main window brings it back.
    let float = f
        .app
        .views
        .iter()
        .position(|(_, v)| v.window != "main")
        .unwrap();
    let menu = right_click_tab(&mut f, float, MIXER);
    assert_eq!(
        menu,
        [
            item("Move to new window"),
            item("Move to main window"),
            item("Close")
        ]
    );
    choose(&mut f, float, "Move to main window");
    println!("moved back: {}", describe(&f.app.model.layout));
    assert!(f.app.model.layout.is_shown(MIXER) && !f.app.model.layout.is_floating(MIXER));
    assert_eq!(f.app.views.len(), 1, "the floating window is gone");

    let main = view_of(&f, "main");
    right_click_tab(&mut f, main, MIXER);
    choose(&mut f, main, "Close");
    println!("closed: {}", describe(&f.app.model.layout));
    assert!(!f.app.model.layout.is_shown(MIXER));
    assert!(f.app.model.layout.closed_panels.iter().any(|p| p == MIXER));
}

#[test]
fn a_panel_that_cannot_be_closed_has_no_close_item() {
    // The main toolbar is a bar: it has no tab to click, so the action the tab would submit is
    // submitted as the dock does.
    let mut f = Fixture::new();
    let bar = toolbar_panel_id(MAIN_TOOLBAR);
    let main = view_of(&f, "main");
    let titles = menu_items(&mut f);
    let at = zonus_ui::Point::new(400.0, 300.0);
    let action = DockAction::TabMenu {
        panel: bar.clone(),
        at,
    };
    f.with(|a, h| a.dock(h, main, &action));
    f.h.frame();
    let menu = menu_opened(&mut f, &bar, &titles);
    assert_eq!(
        menu,
        [item("Move to new window"), item("Move to main window")]
    );

    // Move to main window: the bar goes to its default side (the top) and stays in the main window.
    choose(&mut f, main, "Move to main window");
    println!("after: {}", describe(&f.app.model.layout));
    assert!(f.app.model.layout.is_shown(&bar) && !f.app.model.layout.is_floating(&bar));
}
