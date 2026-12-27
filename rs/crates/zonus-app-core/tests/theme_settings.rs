//! The theme settings (P6 step 8): the theme chosen, following the OS with a dark and a light
//! pick, user theme files, their contrast warnings, and `ui.json`. New behaviour: the C++ app had
//! one theme and only wrote its name.

use zonus_app_core::theme_settings::*;
use zonus_app_core::ui_settings::UiSettings;
use zonus_box::json::{self, Spacing};

fn catalog() -> ThemeCatalog {
    let mut c = ThemeCatalog::new(["Dark", "Light", "High Contrast"]);
    c.add_user("Paper", vec![]);
    c.add_user(
        "Night Owl",
        vec!["text.body on panel: 2.10:1, needs 4.5:1".into()],
    );
    c
}

fn ui_from(text: &str) -> UiSettings {
    let mut ui = UiSettings::default();
    assert!(ui.from_value(&json::parse(text).unwrap()), "{text}");
    ui
}

#[test]
fn a_cpp_ui_json_keeps_its_theme_and_does_not_follow_the_os() {
    let ui = ui_from(r#"{ "theme": "dark", "uiScale": 1.25 }"#);
    let s = ThemeSettings::read(&ui);
    println!("{s:?}");
    assert_eq!(s.theme, "dark");
    assert!(!s.follow_system);
    assert_eq!((s.dark.as_str(), s.light.as_str()), ("dark", "light"));
    assert_eq!(s.active(&catalog(), Some(Appearance::Light)), "Dark");
    // Read alone, nothing new is written: the C++ file goes back as it came.
    let text = json::to_string(&ui.to_value(), Spacing::Compact);
    println!("{text}");
    assert!(!text.contains("themeFollowsSystem"), "{text}");
}

#[test]
fn stored_ids_are_the_cpp_form_for_built_ins_and_the_name_for_user_themes() {
    let c = catalog();
    for (name, id) in [
        ("Dark", "dark"),
        ("Light", "light"),
        ("High Contrast", "high-contrast"),
        ("Paper", "Paper"),
        ("Night Owl", "Night Owl"),
    ] {
        println!("{name:?} <-> {id:?}");
        assert_eq!(c.id_of(name), id);
        assert_eq!(c.name_of(id), Some(name));
    }
    assert_eq!(c.name_of("Gone"), None);
}

#[test]
fn following_the_os_takes_its_pick_and_an_unknown_os_keeps_the_chosen_theme() {
    let c = catalog();
    let mut s = ThemeSettings::default();
    s.choose(&c, "Paper");
    s.set_follow_system(true);
    s.set_pick(&c, Appearance::Light, "High Contrast");
    for (os, want) in [
        (Some(Appearance::Dark), "Dark"),
        (Some(Appearance::Light), "High Contrast"),
        (None, "Paper"),
    ] {
        println!("{os:?} -> {:?}", s.active(&c, os));
        assert_eq!(s.active(&c, os), want);
    }
}

#[test]
fn choosing_a_theme_stops_following_the_os() {
    let c = catalog();
    let mut s = ThemeSettings {
        follow_system: true,
        ..ThemeSettings::default()
    };
    s.choose(&c, "Light");
    assert!(!s.follow_system);
    assert_eq!(s.theme, "light");
    assert_eq!(s.active(&c, Some(Appearance::Dark)), "Light");
}

#[test]
fn a_theme_whose_file_is_gone_falls_back_to_the_default() {
    let c = catalog();
    let ui = ui_from(
        r#"{ "theme": "Vanished", "themeFollowsSystem": true, "themeDark": "Gone", "themeLight": "Paper" }"#,
    );
    let s = ThemeSettings::read(&ui);
    for (os, want) in [
        (None, "Dark"),
        (Some(Appearance::Dark), "Dark"),
        (Some(Appearance::Light), "Paper"),
    ] {
        println!("{os:?} -> {:?}", s.active(&c, os));
        assert_eq!(s.active(&c, os), want);
    }
    // Nothing is rewritten by reading: the name stays for when the file is back.
    let mut back = ui.clone();
    s.write(&mut back);
    assert_eq!(back, ui);
}

#[test]
fn written_to_ui_json_after_the_cpp_keys_and_read_back() {
    let c = catalog();
    let cpp = r#"{ "theme": "dark", "uiScale": 1.0 }"#;
    let mut ui = ui_from(cpp);
    let before = json::to_string(&ui.to_value(), Spacing::Compact);
    let mut s = ThemeSettings::read(&ui);
    s.choose(&c, "Night Owl");
    s.set_follow_system(true);
    s.set_pick(&c, Appearance::Dark, "High Contrast");
    s.write(&mut ui);
    let after = json::to_string(&ui.to_value(), Spacing::Compact);
    println!("before {before}\nafter  {after}");
    assert!(
        after.starts_with(
            r#"{"theme":"Night Owl","themeFollowsSystem":true,"themeDark":"high-contrast","themeLight":"light","metronomeEnabled":"#
        ),
        "{after}"
    );
    assert!(
        ui.others.is_empty(),
        "typed, not kept as unknown: {:?}",
        ui.others
    );
    let again = ThemeSettings::read(&ui_from(&after));
    assert_eq!(again, s);
}

#[test]
fn the_page_shows_what_is_chosen_and_the_warnings_of_a_user_theme() {
    let c = catalog();
    let mut s = ThemeSettings::default();
    s.choose(&c, "Night Owl");
    let page = ThemePage::new(&c, &s, Some(Appearance::Dark));
    println!("{page:?}");
    assert_eq!(
        page.names,
        ["Dark", "Light", "High Contrast", "Paper", "Night Owl"]
    );
    assert_eq!(page.theme, 4);
    assert_eq!((page.dark, page.light), (0, 1));
    assert_eq!(
        page.warnings,
        ["text.body on panel: 2.10:1, needs 4.5:1".to_string()]
    );

    // Following, the theme combo shows the theme the OS's pick gives.
    s.set_follow_system(true);
    let page = ThemePage::new(&c, &s, Some(Appearance::Light));
    println!("{page:?}");
    assert_eq!(page.theme, 1);
    assert!(page.warnings.is_empty());
}

#[test]
fn the_page_actions_edit_the_settings() {
    let c = catalog();
    let mut s = ThemeSettings::default();
    for (action, want) in [
        (ThemeAction::Choose(3), "Paper"),
        (ThemeAction::FollowSystem(true), "Light"),
        (ThemeAction::LightPick(2), "High Contrast"),
        (ThemeAction::FollowSystem(false), "Paper"),
    ] {
        assert!(s.apply(&c, action));
        println!("{action:?} -> {s:?}");
        assert_eq!(s.active(&c, Some(Appearance::Light)), want);
    }
    assert!(!s.apply(&c, ThemeAction::Choose(99)), "out of range");
}

#[test]
fn a_loaded_theme_file_is_copied_into_the_themes_folder() {
    let root = std::env::temp_dir().join(format!("zonus-theme-import-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    let settings = root.join("Zonus");
    let elsewhere = root.join("Downloads");
    std::fs::create_dir_all(&elsewhere).unwrap();
    let src = elsewhere.join("paper.json");
    std::fs::write(&src, r#"{ "name": "Paper", "base": "Light" }"#).unwrap();

    let dir = themes_dir(&settings);
    assert_eq!(dir, settings.join("themes"));
    let copied = import_theme_file(&dir, &src).unwrap();
    println!("{} -> {}", src.display(), copied.display());
    assert_eq!(copied, dir.join("paper.json"));
    assert_eq!(
        std::fs::read_to_string(&copied).unwrap(),
        std::fs::read_to_string(&src).unwrap()
    );
    // A file already in the folder stays where it is; loading it again replaces nothing.
    assert_eq!(import_theme_file(&dir, &copied).unwrap(), copied);
    // A newer file of the same name replaces the copy.
    std::fs::write(&src, r#"{ "name": "Paper", "base": "Dark" }"#).unwrap();
    import_theme_file(&dir, &src).unwrap();
    assert!(
        std::fs::read_to_string(&copied)
            .unwrap()
            .contains("\"Dark\"")
    );
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn stored_over_what_is_in_ui_json_now_and_never_over_a_broken_file() {
    let dir = std::env::temp_dir().join(format!("zonus-theme-store-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join("ui.json");
    // What the dialog loaded, then the C++ app changed the scale behind its back.
    std::fs::write(&file, r#"{ "theme": "dark", "uiScale": 1.0 }"#).unwrap();
    let mut s = ThemeSettings::read(&UiSettings::load(&dir).0);
    std::fs::write(&file, r#"{ "theme": "dark", "uiScale": 1.5 }"#).unwrap();
    s.set_follow_system(true);
    store(&dir, &s).unwrap();
    let text = std::fs::read_to_string(&file).unwrap();
    let back = UiSettings::load(&dir).0;
    println!("{text}");
    assert_eq!(back.ui_scale, 1.5, "the other program's change is kept");
    assert_eq!(ThemeSettings::read(&back), s);

    std::fs::write(&file, "{ not json").unwrap();
    let err = store(&dir, &s).unwrap_err();
    println!("{err}");
    assert_eq!(std::fs::read_to_string(&file).unwrap(), "{ not json");
    let _ = std::fs::remove_dir_all(&dir);
}
