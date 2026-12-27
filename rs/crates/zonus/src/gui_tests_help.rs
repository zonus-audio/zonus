//! The Help menu's notices and View > Toolbar, driven as the app is (C++ `MainComponentPerform`'s
//! `about`, `pluginFormats`, `toggleToolbar`).

use super::*;
use zonus_app_core::command_surfaces::MAIN_TOOLBAR_ID;
use zonus_app_core::dock_layout::toolbar_panel_id;
use zonus_app_core::ui_settings::UiSettings;

/// About Zonus: a window opened once, closed by OK or Return; the ASIO logo and notice in it only while
/// the sound runs through ASIO.
#[test]
fn about_opens_once_and_names_asio_while_it_is_used() {
    use zonus_ui::accesskit::Role;
    for asio in [true, false] {
        let mut f = Fixture::new();
        if asio {
            f.app.audio.device.as_mut().unwrap().backend = zonus_io_api::BackendKind::Asio;
        }
        f.command(commands::ABOUT);
        let win = f.app.settings_ui.about.as_ref().expect("the window").0;
        f.command(commands::ABOUT);
        assert_eq!(f.app.settings_ui.about.as_ref().unwrap().0, win, "once");
        f.h.set_window(win);
        f.h.frame();
        let suffix = if asio { "-about-asio" } else { "-about" };
        snapshot_window_into(&mut f, win, "ZONUS_SETTINGS_SNAPSHOT", suffix);
        let labels = f.h.access().all(Role::Label);
        let says =
            |t: &str| (labels.iter()).any(|n| n.node.value().is_some_and(|v| v.starts_with(t)));
        assert!(says(&format!("Zonus {}", env!("CARGO_PKG_VERSION"))));
        assert_eq!(says(zonus_app_ui::asio_logo::NOTICE), asio);
        let logo = (f.h.access().all(Role::Image).iter())
            .any(|n| n.node.label() == Some(zonus_app_ui::asio_logo::LABEL));
        assert_eq!(logo, asio);
        if asio {
            f.h.click_on(Role::Button, Some("OK"));
        } else {
            f.h.key(zonus_ui::NamedKey::Enter);
        }
        f.deliver();
        assert!(f.app.settings_ui.about.is_none(), "closed");
    }
}

#[test]
fn plug_in_formats_says_what_is_hosted() {
    let mut f = Fixture::new();
    f.command(commands::PLUGIN_FORMATS);
    let formats = f.s.alerts.last().expect("the formats' notice").clone();
    assert_eq!(formats.title, "Plug-in Formats");
    assert!(
        formats.text.contains("CLAP") && formats.text.contains("VST3"),
        "{}",
        formats.text
    );
}

#[test]
fn view_toolbar_hides_and_shows_the_command_toolbar_and_keeps_it() {
    let dir = std::env::temp_dir().join(format!("zonus-toolbar-toggle-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let mut f = Fixture::new();
    f.app.model.dir = Some(dir.clone());
    let panel = toolbar_panel_id(MAIN_TOOLBAR_ID);
    let tick = |f: &Fixture| (f.app.ticked())(commands::TOGGLE_TOOLBAR);
    assert!(f.app.model.layout.is_shown(&panel));
    assert_eq!(tick(&f), Some(true));

    f.command(commands::TOGGLE_TOOLBAR);
    assert!(!f.app.model.layout.is_shown(&panel), "hidden in the dock");
    assert_eq!(tick(&f), Some(false), "View > Toolbar unticked");
    let kept = UiSettings::load(&dir).0;
    // The toolbars as the next start reads them: none written means the defaults, shown.
    let main = |s: &UiSettings| {
        let bars = zonus_app_core::command_surface_merge::toolbars_from_value(&s.toolbars);
        match bars.iter().find(|t| t.id == MAIN_TOOLBAR_ID) {
            Some(t) => Some(t.visible),
            None => bars.is_empty().then_some(true),
        }
    };
    assert_eq!(main(&kept), Some(false), "kept in ui.json");

    f.command(commands::TOGGLE_TOOLBAR);
    assert!(f.app.model.layout.is_shown(&panel), "shown again");
    assert_eq!(tick(&f), Some(true));
    assert_eq!(main(&UiSettings::load(&dir).0), Some(true));
    let _ = std::fs::remove_dir_all(&dir);
}
