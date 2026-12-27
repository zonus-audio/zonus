//! Edit Macros and Browse Presets through the command dispatch the menus use (C++
//! `MainComponentPerform`): Edit Macros opens the Settings window on its Macros tab, Browse
//! Presets shows the Browser on its Presets tab for the selected track.

use super::*;

#[test]
fn edit_macros_opens_settings_on_its_macros_tab() {
    let mut f = Fixture::new();
    assert!(
        f.app.settings_ui.window().is_none(),
        "no Settings window yet"
    );
    f.command(commands::EDIT_MACROS);
    let win = settings::settings_window(&f);
    let on_macros = f
        .app
        .settings_ui
        .view_mut()
        .expect("the Settings view")
        .macros_tab_selected(&mut f.h.ui);
    println!("settings window {win:?}, Macros tab selected {on_macros}");
    assert!(on_macros, "Settings opens on its Macros tab");
}

#[test]
fn browse_presets_shows_the_presets_tab_for_the_selected_track() {
    let mut f = Fixture::new();
    let track = f
        .app
        .session
        .project
        .add_track("Guitar", zonus_box::Uuid::nil());
    f.app.view.select_track(Some(track));
    f.with(|a, h| a.show_browser(h.ui()));
    // Another tab in front first, so the Presets tab can only come from the command.
    let browser = f.app.views[0].1.browser.as_ref().expect("the Browser");
    browser.select_tab(&mut f.h.ui, 0);
    f.command(commands::BROWSE_PRESETS);
    let tab = Some(
        f.app.views[0]
            .1
            .browser
            .as_ref()
            .expect("the Browser")
            .tab(&mut f.h.ui),
    );
    let shown = f
        .app
        .model
        .layout
        .is_shown(zonus_app_core::dock_layout::BROWSER);
    let selected = f.app.view.selected_track();
    println!(
        "browser shown {shown}, tab {tab:?} (presets is {}), selected {selected:?} (track {track:?})",
        zonus_app_ui::browser_view::PRESETS_TAB
    );
    assert!(shown, "the Browser is shown");
    assert_eq!(
        tab,
        Some(zonus_app_ui::browser_view::PRESETS_TAB),
        "on its Presets tab"
    );
    assert_eq!(selected, Some(track), "the selected track stays selected");
}
