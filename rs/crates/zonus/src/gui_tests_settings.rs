//! The Settings window driven as the app is (lane I): ⌘, opens it once, its Appearance tab loads a
//! theme file and wears it with the contrast it fails shown, follows the OS with its dark and
//! light picks, and its close button puts it away. No settings folder: nothing is written.
//! `ZONUS_SETTINGS_SNAPSHOT=<file.ppm>` also renders the window as it goes, for a look.

use super::*;

pub(super) fn settings_window(f: &Fixture) -> WindowKey {
    f.app.settings_ui.window().expect("the Settings window")
}

/// A click on the widget of `role` labelled `label` that is shown in `win`: the access tree holds
/// every tab's page, each with its own "Menu", "Reset", "Down", and a hidden one can come first.
pub(super) fn click_shown(f: &mut Fixture, win: WindowKey, role: Role, label: &str) {
    let node =
        f.h.access()
            .all(role)
            .into_iter()
            .filter(|n| n.label() == Some(label))
            .find(|n| f.h.ui.hit_test(win, n.centre()) == Some(n.widget()))
            .unwrap_or_else(|| panic!("no {role:?} {label:?} shown"));
    f.h.click(node.centre());
    f.deliver();
}

/// Tab `name` shown: clicked in the strip, or chosen from the "»" menu when it waits behind it.
pub(super) fn open_tab(f: &mut Fixture, name: &str) {
    // A tab behind the menu is still in the tree, with no room in the strip.
    let in_strip =
        f.h.access()
            .find(Role::Tab, Some(name))
            .is_some_and(|n| n.bounds.is_some_and(|b| b.w > 0.0));
    if !in_strip {
        f.h.click_on(Role::Button, Some("More tabs"));
        f.h.frame();
        let item =
            f.h.access()
                .nodes()
                .into_iter()
                .find(|n| n.label() == Some(name) && n.role() != Role::Tab)
                .unwrap_or_else(|| panic!("no {name:?} behind the strip's menu"));
        f.h.click(item.centre());
    } else {
        f.h.click_on(Role::Tab, Some(name));
    }
    f.deliver();
    f.h.frame();
}

fn worn(f: &Fixture) -> String {
    f.h.ui.theme().name.clone()
}

/// The name in the theme file the built-in devices' editors get (`theme/1`).
fn devices_wear(f: &Fixture) -> String {
    let json = f.app.audio.device_theme_json();
    let at = json.find("\"name\": \"").map(|i| i + 9).unwrap_or(0);
    json[at..].split('"').next().unwrap_or_default().to_owned()
}

#[test]
fn settings_open_once_and_wear_a_loaded_theme_then_follow_the_os() {
    let mut f = Fixture::new();
    assert_eq!(worn(&f), "Dark", "C++'s theme at start");
    assert_eq!(devices_wear(&f), "Dark", "and the devices'");
    assert!(f.key("Cmd+,"));
    let win = settings_window(&f);
    assert!(f.key("Cmd+,"));
    assert_eq!(
        settings_window(&f),
        win,
        "the command again opens no second one"
    );
    let titles: Vec<&str> = f.s.opened.iter().map(|s| s.title.as_str()).collect();
    println!("opened {titles:?}");
    assert_eq!(titles.iter().filter(|t| **t == "Settings").count(), 1);

    // A theme whose body text is unreadable on its panels: loaded all the same, with the warning.
    let dir = std::env::temp_dir().join(format!("zonus-gui-theme-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join("murky.json");
    std::fs::write(
        &file,
        r##"{ "name": "Murky", "base": "Dark", "colours": { "zonus.text": "#2a2b30" } }"##,
    )
    .unwrap();
    f.s.files.push_back(vec![file]);
    f.h.set_window(win);
    f.h.frame();
    // The window opens on Shortcuts, as C++'s.
    open_tab(&mut f, "Appearance");
    snapshot_window_into(&mut f, win, "ZONUS_SETTINGS_SNAPSHOT", "-dark");
    f.h.click_on(Role::Button, Some("Load Theme..."));
    f.deliver();
    assert_eq!(worn(&f), "Murky");
    assert_eq!(
        devices_wear(&f),
        "Murky",
        "a loaded theme reaches the devices too"
    );
    snapshot_window_into(&mut f, win, "ZONUS_SETTINGS_SNAPSHOT", "-murky");
    println!("page {:?}", f.app.theme_page());
    let labels: Vec<String> =
        f.h.access()
            .all(Role::Label)
            .into_iter()
            .filter_map(|n| n.node.value().map(str::to_string))
            .collect();
    let warning = labels
        .iter()
        .find(|l| l.contains("Murky"))
        .unwrap_or_else(|| panic!("a warning about Murky: {labels:?}"));
    println!("{warning}");
    assert!(warning.contains("zonus.text on zonus.header"), "{warning}");
    assert_eq!(
        f.app.model.settings.theme, "Murky",
        "the choice is in the settings"
    );

    // Following the OS: dark wears the dark pick, light the light pick.
    f.h.click_on(Role::Switch, Some("Follow the system's appearance"));
    f.deliver();
    f.with(|a, h| a.appearance_changed(h.ui(), zonus_ui::Appearance::Dark));
    assert_eq!(worn(&f), "Dark");
    f.with(|a, h| a.appearance_changed(h.ui(), zonus_ui::Appearance::Light));
    assert_eq!(worn(&f), "Light");
    println!("the devices wear {:?}", devices_wear(&f));
    assert_eq!(devices_wear(&f), "Light");
    let follow = f.app.model.settings.theme_follow.clone().unwrap();
    println!("{follow:?}");
    assert!(follow.follows_system);

    f.with(|a, h| a.close_requested(h, win));
    assert!(f.app.settings_ui.window().is_none());
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn with_a_settings_folder_a_loaded_theme_is_kept_there_and_its_folder_is_shown() {
    let mut f = Fixture::new();
    let root = std::env::temp_dir().join(format!("zonus-gui-themes-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    let settings = root.join("Zonus");
    std::fs::create_dir_all(&settings).unwrap();
    std::fs::write(settings.join("ui.json"), r#"{ "theme": "dark" }"#).unwrap();
    f.app.model.dir = Some(settings.clone());
    let picked = root.join("warm.json");
    std::fs::write(&picked, r#"{ "name": "Warm", "base": "Dark" }"#).unwrap();

    assert!(f.key("Cmd+,"));
    let win = settings_window(&f);
    f.h.set_window(win);
    f.h.frame();
    open_tab(&mut f, "Appearance");
    f.h.click_on(Role::Button, Some("Show Themes Folder"));
    f.deliver();
    let themes = settings.join("themes");
    println!("revealed {:?}", f.s.revealed);
    assert_eq!(f.s.revealed, std::slice::from_ref(&themes));
    assert!(themes.is_dir(), "made before it is shown");

    f.s.files.push_back(vec![picked]);
    f.h.click_on(Role::Button, Some("Load Theme..."));
    f.deliver();
    assert_eq!(worn(&f), "Warm");
    assert!(themes.join("warm.json").is_file(), "copied into the folder");
    let ui = std::fs::read_to_string(settings.join("ui.json")).unwrap();
    println!("{ui}");
    assert!(ui.contains("\"theme\": \"Warm\""), "{ui}");
    let _ = std::fs::remove_dir_all(root);
}

/// Each built-in theme `ui.json` names is worn from the start by every window, the corpus's FX
/// project in the main window and the Settings window, rendered into `ZONUS_SETTINGS_SNAPSHOT`
/// for a look. (From the start: the views do not drop their laid-out text on a theme change yet.)
#[test]
fn each_built_in_theme_is_worn_from_the_start() {
    for (id, name, tag) in [
        ("dark", "Dark", "dark"),
        ("light", "Light", "light"),
        ("high-contrast", "High Contrast", "high-contrast"),
    ] {
        let Some((_dir, copy)) = corpus_copy("fx-chains.zproj", &format!("theme-{tag}")) else {
            return;
        };
        let mut model = ShellModel::load(None);
        model.settings.theme = id.into();
        let mut f = Fixture::with_model(model);
        println!("{id} -> {}", worn(&f));
        assert_eq!(worn(&f), name);
        f.with(|a, _| a.open_path(&copy)).unwrap();
        let track = f.app.session.project.tracks()[0];
        f.app.view.select_track(Some(track));
        f.with(|a, h| a.refresh_arrangement(h.ui()));
        for _ in 0..3 {
            f.deliver();
        }
        let main = f.app.main_window().unwrap();
        snapshot_window_into(
            &mut f,
            main,
            "ZONUS_SETTINGS_SNAPSHOT",
            &format!("-main-{tag}"),
        );
        assert!(f.key("Cmd+,"));
        let win = settings_window(&f);
        f.h.set_window(win);
        f.h.frame();
        snapshot_window_into(&mut f, win, "ZONUS_SETTINGS_SNAPSHOT", &format!("-{tag}"));
    }
}

/// Settings > Metronome: a beat of 4/4 clicked becomes an accent in the user's patterns and in
/// what the engine's click plays; "Click during recording" off reaches the engine too.
#[test]
fn the_metronome_tab_edits_the_users_click_and_the_engine_hears_it() {
    use zonus_model::timeline::TimeSignature;
    let mut f = Fixture::new();
    assert!(f.key("Cmd+,"));
    let win = settings_window(&f);
    f.h.set_window(win);
    f.h.frame();
    open_tab(&mut f, "Metronome");
    snapshot_window_into(&mut f, win, "ZONUS_SETTINGS_SNAPSHOT", "-metronome");

    f.h.click_on(Role::Button, Some("1"));
    f.deliver();
    let four = TimeSignature {
        numerator: 4,
        denominator: 4,
    };
    let mine = f
        .app
        .model
        .settings
        .metronome_patterns
        .pattern_for(four)
        .to_text();
    let heard = f
        .app
        .audio
        .handle
        .metronome_settings()
        .current_patterns()
        .map(|p| p.pattern_for(four).to_text());
    println!("4/4 mine {mine:?}, the engine's {heard:?}");
    assert_eq!(mine, "ABBB", "the downbeat cycled to an accent");
    assert_eq!(heard.as_deref(), Some("ABBB"));

    f.h.click_on(Role::Switch, Some("Click during recording"));
    f.deliver();
    let m = f.app.audio.handle.metronome_settings();
    println!("during recording: {}", m.runs_during_recording());
    assert!(!m.runs_during_recording());
    assert!(!f.app.model.settings.metronome_during_recording);
    snapshot_window_into(&mut f, win, "ZONUS_SETTINGS_SNAPSHOT", "-metronome-edited");
}

/// Project Settings: opened once; "Reset to bar 1" puts the grid back, and a beat clicked on the
/// Metronome tab becomes this project's pattern, which the engine plays and one undo takes back.
#[test]
fn project_settings_reset_the_grid_and_give_the_song_its_own_pattern() {
    use zonus_model::timeline::TimeSignature;
    let mut f = Fixture::new();
    f.app.session.project.set_grid_beat_offset(1.5);
    f.command(commands::PROJECT_SETTINGS);
    let win = f
        .app
        .settings_ui
        .project
        .window()
        .expect("Project Settings");
    f.command(commands::PROJECT_SETTINGS);
    assert_eq!(f.app.settings_ui.project.window(), Some(win), "opened once");
    f.h.set_window(win);
    f.h.frame();
    snapshot_window_into(&mut f, win, "ZONUS_SETTINGS_SNAPSHOT", "-project-audio");

    open_tab(&mut f, "Timeline");
    f.h.click_on(Role::Button, Some("Reset to bar 1"));
    f.deliver();
    println!("grid {}", f.app.session.project.grid_beat_offset());
    assert_eq!(f.app.session.project.grid_beat_offset(), 0.0);

    open_tab(&mut f, "Metronome");
    snapshot_window_into(&mut f, win, "ZONUS_SETTINGS_SNAPSHOT", "-project-metronome");
    f.h.click_on(Role::Button, Some("2"));
    f.deliver();
    let four = TimeSignature {
        numerator: 4,
        denominator: 4,
    };
    let song = f
        .app
        .session
        .project
        .metronome_pattern_overrides()
        .find(four)
        .map(|p| p.to_text());
    let heard = f
        .app
        .audio
        .handle
        .metronome_settings()
        .current_patterns()
        .map(|p| p.pattern_for(four).to_text());
    println!("4/4 the song's {song:?}, the engine's {heard:?}");
    // Beat 2 was a plain beat: the next in the cycle is off.
    assert_eq!(song.as_deref(), Some("D.BB"));
    assert_eq!(heard.as_deref(), Some("D.BB"));
    f.command(commands::UNDO);
    assert!(
        f.app
            .session
            .project
            .metronome_pattern_overrides()
            .find(four)
            .is_none(),
        "one undo"
    );
    // The window shows the undo when the loop is next idle: 4/4 has no pattern of its own, so its
    // Reset has nothing to hand back.
    let reset_live = |f: &mut Fixture| {
        f.h.frame();
        f.h.access()
            .all(Role::Button)
            .into_iter()
            .filter(|n| n.label() == Some("Reset"))
            .any(|n| !n.node.is_disabled())
    };
    assert!(reset_live(&mut f), "not shown again yet");
    f.with(|a, h| a.settings_windows_idle(h, std::time::Instant::now()));
    assert!(!reset_live(&mut f), "the undo shown");
    f.with(|a, h| a.close_requested(h, win));
    assert!(f.app.settings_ui.project.window().is_none());
}

/// Settings > Macros: New makes "Macro 1"; Add Command's picker filters as it is typed and Enter
/// adds the first match and stays open for the next; the macro then holds the steps in order.
#[test]
fn a_macro_is_made_and_given_steps_from_the_picker() {
    let mut f = Fixture::new();
    assert!(f.key("Cmd+,"));
    let win = settings_window(&f);
    f.h.set_window(win);
    f.h.frame();
    open_tab(&mut f, "Macros");
    click_shown(&mut f, win, Role::Button, "New");
    let names: Vec<String> = f
        .app
        .model
        .macros
        .all()
        .iter()
        .map(|m| m.name.clone())
        .collect();
    println!("macros {names:?}");
    assert_eq!(names, ["Macro 1"]);

    click_shown(&mut f, win, Role::Button, "Add Command");
    f.h.type_text("split at playhead");
    f.deliver();
    snapshot_window_into(&mut f, win, "ZONUS_SETTINGS_SNAPSHOT", "-macros-picker");
    f.h.key(zonus_ui::NamedKey::Enter);
    f.deliver();
    f.h.type_text("select all");
    f.deliver();
    f.h.key(zonus_ui::NamedKey::Enter);
    f.deliver();
    let ctx = zonus_app_core::commands::NameContext::default();
    let steps: Vec<String> = f.app.model.macros.all()[0]
        .steps
        .iter()
        .filter_map(|s| f.app.model.command_name(*s, &ctx).map(|n| n.0))
        .collect();
    println!("steps {steps:?}");
    assert_eq!(steps.len(), 2, "{steps:?}");
    assert_eq!(steps[0], "Split at Playhead");
    f.h.key(zonus_ui::NamedKey::Escape);
    f.deliver();
    snapshot_window_into(&mut f, win, "ZONUS_SETTINGS_SNAPSHOT", "-macros");
}

/// Settings > Context Menus: Track chosen, a command added from the picker lands in the model's
/// Track section at once (the menu reads it as it opens); Reset empties it. Settings > Menus: a
/// row moved down in the Edit menu moves in the model's menu bar.
#[test]
fn the_context_menus_and_menus_tabs_edit_the_shell_model() {
    use zonus_app_core::command_surfaces::CommandItem;
    use zonus_app_core::commands as ids;
    let mut f = Fixture::new();
    assert!(f.key("Cmd+,"));
    let win = settings_window(&f);
    f.h.set_window(win);
    f.h.frame();
    open_tab(&mut f, "Context Menus");
    click_shown(&mut f, win, Role::ComboBox, "Menu");
    f.h.click_on(Role::MenuItemCheckBox, Some("Track"));
    f.deliver();
    click_shown(&mut f, win, Role::Button, "Add Command");
    f.h.type_text("undo");
    f.deliver();
    f.h.key(zonus_ui::NamedKey::Enter);
    f.deliver();
    f.h.key(zonus_ui::NamedKey::Escape);
    f.deliver();
    println!("track section {:?}", f.app.model.context_menus.track);
    assert_eq!(
        f.app.model.context_menus.track,
        [CommandItem::Command(ids::UNDO.0 as i32)]
    );
    assert!(f.app.model.context_menus.clip.is_empty());
    assert!(!matches!(
        f.app.model.settings.context_menus,
        zonus_box::Value::Void
    ));
    snapshot_window_into(&mut f, win, "ZONUS_SETTINGS_SNAPSHOT", "-context-menus");
    click_shown(&mut f, win, Role::Button, "Reset");
    assert!(
        f.app.model.context_menus.track.is_empty(),
        "Reset empties the section"
    );

    // Down moves the picker's highlight to the second match; Enter adds that one, and the new row
    // is the list's selection.
    let mut expected = zonus_app_core::command_list::CommandPicker::new(
        zonus_app_core::command_list::picker_entries(
            &f.app.model,
            &zonus_app_core::commands::NameContext::default(),
            &|_| true,
        ),
    );
    expected.set_query("clip");
    let second = expected.entries[expected.shown[1]].clone();
    println!("second match for clip: {}", second.name);
    click_shown(&mut f, win, Role::Button, "Add Command");
    f.h.type_text("clip");
    f.deliver();
    f.h.key(zonus_ui::NamedKey::ArrowDown);
    f.deliver();
    f.h.key(zonus_ui::NamedKey::Enter);
    f.deliver();
    f.h.key(zonus_ui::NamedKey::Escape);
    f.deliver();
    assert_eq!(
        f.app.model.context_menus.track,
        [CommandItem::Command(second.id.0 as i32)]
    );
    f.h.frame();
    let chosen: Vec<String> =
        f.h.access()
            .all(Role::ListBoxOption)
            .into_iter()
            .filter(|n| n.node.is_selected() == Some(true))
            .filter_map(|n| n.label().map(str::to_owned))
            .collect();
    println!("chosen rows {chosen:?}");
    assert!(
        chosen.contains(&second.name),
        "the added row is chosen in the list"
    );

    open_tab(&mut f, "Menus");
    let edit = f.app.model.menu_bar.menus[1].clone();
    println!("menu {:?}: {} items", edit.title, edit.items.len());
    click_shown(&mut f, win, Role::ComboBox, "Menu");
    f.h.click_on(Role::MenuItemCheckBox, Some(edit.title.as_str()));
    f.deliver();
    let CommandItem::Command(first) = edit.items[0] else {
        panic!("the menu starts with a command: {:?}", edit.items[0]);
    };
    let ctx = zonus_app_core::commands::NameContext::default();
    let first = f
        .app
        .model
        .command_name(ids::CommandId(first as u32), &ctx)
        .unwrap()
        .0;
    f.h.click_on(Role::ListBoxOption, Some(first.as_str()));
    f.deliver();
    click_shown(&mut f, win, Role::Button, "Down");
    let after = &f.app.model.menu_bar.menus[1].items;
    assert_eq!(after[1], edit.items[0], "the first row moved down");
    assert_eq!(after[0], edit.items[1]);
    snapshot_window_into(&mut f, win, "ZONUS_SETTINGS_SNAPSHOT", "-menus");
}

/// Settings > Toolbar: New makes "Toolbar" (the name typed over the picker, Return), with a strip in
/// the main window; a command picked for it shows there as a button at once; hidden and shown
/// again through "Show toolbar"; Delete takes it and its slot away.
#[test]
fn a_toolbar_is_made_filled_hidden_and_deleted_from_the_toolbar_tab() {
    use zonus_app_core::dock_layout::toolbar_panel_id;
    let mut f = Fixture::new();
    let main = f.app.views[0].0;
    assert!(f.key("Cmd+,"));
    let win = settings_window(&f);
    f.h.set_window(win);
    f.h.frame();
    open_tab(&mut f, "Toolbar");
    click_shown(&mut f, win, Role::Button, "New");
    f.h.key(zonus_ui::NamedKey::Enter);
    f.deliver();
    let made = f.app.model.toolbars.last().unwrap().clone();
    println!("made {:?} ({})", made.name, made.id);
    assert_eq!(made.name, "Toolbar");
    let panel = toolbar_panel_id(&made.id);
    assert!(f.app.model.layout.is_shown(&panel), "a slot in the layout");
    assert!(
        f.h.ui.dock_panel(&panel).is_some(),
        "a strip in the main window"
    );

    click_shown(&mut f, win, Role::Button, "Add Command");
    f.h.type_text("undo");
    f.deliver();
    f.h.key(zonus_ui::NamedKey::Enter);
    f.deliver();
    f.h.key(zonus_ui::NamedKey::Escape);
    f.deliver();
    let items = &f.app.model.toolbars.last().unwrap().items;
    println!("items {items:?}");
    assert!(
        items.contains(&zonus_app_core::command_surfaces::CommandItem::Command(
            zonus_app_core::commands::UNDO.0 as i32
        ))
    );
    let strip = f.h.ui.dock_panel(&panel).unwrap();
    f.h.set_window(main);
    f.h.frame();
    let on_strip =
        f.h.access()
            .all(Role::Button)
            .into_iter()
            .filter(|n| f.h.ui.parent(n.widget()) == Some(strip))
            .filter_map(|n| n.label().map(str::to_owned))
            .collect::<Vec<_>>();
    println!("strip {on_strip:?}");
    assert!(
        on_strip.iter().any(|l| l == "Undo"),
        "the button is on the strip at once"
    );
    f.h.set_window(win);
    f.h.frame();
    snapshot_window_into(&mut f, win, "ZONUS_SETTINGS_SNAPSHOT", "-toolbar");
    snapshot_window_into(&mut f, main, "ZONUS_SETTINGS_SNAPSHOT", "-toolbar-main");

    click_shown(&mut f, win, Role::CheckBox, "Show toolbar");
    assert!(!f.app.model.layout.is_shown(&panel), "hidden");
    click_shown(&mut f, win, Role::CheckBox, "Show toolbar");
    assert!(f.app.model.layout.is_shown(&panel), "shown again");

    click_shown(&mut f, win, Role::Button, "Delete");
    assert!(f.app.model.toolbars.iter().all(|t| t.id != made.id));
    assert!(!f.app.model.layout.mentions_panel(&panel));
}

/// The first node of `role` whose label contains `text` and that is shown in `win`.
fn shown_containing(
    f: &mut Fixture,
    win: WindowKey,
    role: Role,
    text: &str,
) -> zonus_ui_testkit::AccessNode {
    f.h.access()
        .all(role)
        .into_iter()
        .filter(|n| n.label().is_some_and(|l| l.contains(text)))
        .find(|n| f.h.ui.hit_test(win, n.centre()).is_some())
        .unwrap_or_else(|| panic!("no {role:?} containing {text:?} shown"))
}

/// Settings > Shortcuts (it opens there, as C++): the search finds Redo; a combination pressed
/// after Add Key... is Redo's at once, in the keys the app answers to; Undo's key asked about
/// before it moves; the key's menu removes it; Reset to Defaults asks, then hands Undo's back.
#[test]
fn a_key_is_given_taken_from_another_and_reset_in_the_shortcuts_tab() {
    use zonus_app_core::commands::{REDO, UNDO};
    let mut f = Fixture::new();
    assert!(f.key("Cmd+,"));
    let win = settings_window(&f);
    f.h.set_window(win);
    f.h.frame();
    let field = f.h.access().all(Role::TextInput)[0].clone();
    f.h.click(field.centre());
    f.h.type_text("redo");
    f.deliver();
    let rows = f.app.shortcuts_shown().rows.clone();
    println!(
        "found {:?}",
        rows.iter().map(|r| r.name.as_str()).collect::<Vec<_>>()
    );
    assert!(
        rows.iter()
            .any(|r| r.item == Some(zonus_app_core::shortcuts_page::Item::Command(REDO)))
    );
    let row = shown_containing(&mut f, win, Role::ListBoxOption, "Redo");
    f.h.click(row.centre());
    f.deliver();
    snapshot_window_into(&mut f, win, "ZONUS_SETTINGS_SNAPSHOT", "-shortcuts");

    click_shown(&mut f, win, Role::Button, "Add Key...");
    f.h.frame();
    assert!(f.h.shortcut("Cmd+Alt+Shift+J"));
    f.deliver();
    let chord: zonus_ui::Shortcut = "Cmd+Alt+Shift+J".parse().unwrap();
    println!("redo keys {:?}", f.app.model.keymap.keys_for(REDO));
    assert_eq!(
        f.app.shortcuts.find(&chord.press()),
        Some(&REDO),
        "the app answers to it now"
    );

    let undo = f.app.model.keymap.keys_for(UNDO)[0];
    let undo_shortcut = zonus_app_ui::convert::shortcut(&undo).unwrap();
    f.s.answers.push_back(Some(0));
    click_shown(&mut f, win, Role::Button, "Add Key...");
    f.h.frame();
    assert!(f.h.key_event(undo_shortcut.press()));
    f.deliver();
    let asked = f.s.alerts.last().expect("asked first");
    println!("asked: {}", asked.text);
    assert!(asked.text.contains("Undo"));
    assert_eq!(
        f.app.model.keymap.command_for(&undo),
        Some(REDO),
        "re-assigned"
    );

    // The new key's menu: Remove this key.
    let chip = zonus_app_ui::convert::shortcut(
        &f.app.model.keymap.keys_for(REDO).last().copied().unwrap(),
    )
    .unwrap()
    .to_string();
    click_shown(&mut f, win, Role::Button, &chip);
    f.h.click_on(Role::MenuItem, Some("Remove this key"));
    f.deliver();
    assert!(!f.app.model.keymap.keys_for(REDO).contains(&undo));

    f.s.answers.push_back(Some(0));
    click_shown(&mut f, win, Role::Button, "Reset to Defaults");
    assert!(
        f.app.model.keymap.keys_for(UNDO).contains(&undo),
        "Undo's key back"
    );
    assert!(!f.app.model.keymap.keys_for(REDO).contains(&undo));
}

/// Let FX Tails Ring After Stop (C++ `toggleFxTailsAfterStop`): the saved choice reaches the
/// engine at start, the command toggles it there and in the settings, and its menu item ticks.
#[test]
fn letting_fx_tails_ring_after_stop_reaches_the_engine() {
    use zonus_app_core::commands::TOGGLE_FX_TAILS_AFTER_STOP as TAILS;
    let mut model = ShellModel::load(None);
    model.settings.fx_tails_after_stop = false;
    let mut f = Fixture::with_model(model);
    let engine = |f: &Fixture| f.app.audio.handle.settings().fx_tails();
    assert!(!engine(&f), "the saved choice, at start");
    let main = f.app.main_window().unwrap();
    f.h.set_window(main);
    f.h.click_on(Role::MenuItem, Some("Transport"));
    f.deliver();
    let item = "Let FX Tails Ring After Stop";
    let ticked = |f: &mut Fixture| {
        f.h.access()
            .find(Role::MenuItemCheckBox, Some(item))
            .and_then(|n| n.node.toggled())
    };
    println!("menu tick {:?}", ticked(&mut f));
    assert_eq!(
        ticked(&mut f),
        Some(zonus_ui::accesskit::Toggled::False),
        "the menu shows it off"
    );
    snapshot_window_into(&mut f, main, "ZONUS_SETTINGS_SNAPSHOT", "-fx-tails");
    f.h.click_on(Role::MenuItemCheckBox, Some(item));
    f.deliver();
    println!(
        "toggled: engine {} settings {}",
        engine(&f),
        f.app.model.settings.fx_tails_after_stop
    );
    assert!(engine(&f) && f.app.model.settings.fx_tails_after_stop);
    assert_eq!(f.app.ticked()(TAILS), Some(true), "ticked");
    f.h.click_on(Role::MenuItem, Some("Transport"));
    f.deliver();
    assert_eq!(
        ticked(&mut f),
        Some(zonus_ui::accesskit::Toggled::True),
        "and the menu shows it on"
    );
    snapshot_window_into(&mut f, main, "ZONUS_SETTINGS_SNAPSHOT", "-fx-tails-on");
    f.h.click_on(Role::MenuItemCheckBox, Some(item));
    f.deliver();
    assert!(!engine(&f), "off from the menu");
    f.command(TAILS);
    assert!(engine(&f), "the command too");
    f.command(TAILS);
    assert!(!engine(&f) && !f.app.model.settings.fx_tails_after_stop);
    assert_eq!(f.app.ticked()(TAILS), Some(false));
}

/// Settings > Appearance's UI scale applies to every window at once; Settings > Playback's "After
/// stop" reaches the transport (C++'s default, back to where play began, at start); Settings >
/// Editing's selection after a split is the app's setting.
#[test]
fn the_ui_scale_the_stop_and_the_split_selection_take_effect() {
    use zonus_engine::transport::PostStop;
    let mut f = Fixture::new();
    assert_eq!(
        f.app.audio.transport().post_stop(),
        PostStop::ReturnToStart,
        "C++'s default from the start"
    );
    assert!(f.key("Cmd+,"));
    let win = settings_window(&f);
    f.h.set_window(win);
    f.h.frame();
    open_tab(&mut f, "Appearance");
    click_shown(&mut f, win, Role::ComboBox, "UI scale");
    f.h.click_on(Role::MenuItemCheckBox, Some("150%"));
    f.deliver();
    println!("ui scale {}", f.h.ui.ui_scale());
    assert_eq!(f.h.ui.ui_scale(), 1.5);
    assert_eq!(f.app.model.settings.ui_scale, 1.5);
    snapshot_window_into(&mut f, win, "ZONUS_SETTINGS_SNAPSHOT", "-appearance-150");
    // Back to 100 % through the same edit: `click_shown` compares the access tree's platform
    // pixels with `hit_test`'s, which differ at another scale.
    f.with(|a, h| a.general_edit(h, zonus_app_core::general_settings::SettingEdit::UiScale(1)));
    f.h.frame();
    assert_eq!(f.h.ui.ui_scale(), 1.0);

    open_tab(&mut f, "Playback");
    click_shown(&mut f, win, Role::ComboBox, "After stop");
    f.h.click_on(Role::MenuItemCheckBox, Some("Stay where stopped"));
    f.deliver();
    assert_eq!(f.app.audio.transport().post_stop(), PostStop::Stay);
    snapshot_window_into(&mut f, win, "ZONUS_SETTINGS_SNAPSHOT", "-playback");

    open_tab(&mut f, "Editing");
    click_shown(&mut f, win, Role::ComboBox, "Selection after split");
    f.h.click_on(Role::MenuItemCheckBox, Some("None"));
    f.deliver();
    assert_eq!(f.app.model.settings.split_selection, 3);
    snapshot_window_into(&mut f, win, "ZONUS_SETTINGS_SNAPSHOT", "-editing");
}

/// Settings > Shortcuts on lane A's keymap: the Drag context chosen, its Cancel action given a
/// key that shadows a command (both rows say so); a gesture role given the modifiers held when
/// a key is pressed.
#[test]
fn an_action_and_a_gesture_are_changed_in_the_shortcuts_tab() {
    use zonus_app_core::keys::{Key, KeyPress, Mods};
    let mut f = Fixture::new();
    assert!(f.key("Cmd+,"));
    let win = settings_window(&f);
    f.h.set_window(win);
    f.h.frame();
    click_shown(&mut f, win, Role::ComboBox, "Context");
    f.h.click_on(Role::MenuItemCheckBox, Some("Drag"));
    f.deliver();
    let row = shown_containing(&mut f, win, Role::ListBoxOption, "Cancel the drag");
    f.h.click(row.centre());
    f.deliver();
    click_shown(&mut f, win, Role::Button, "Add Key...");
    f.h.frame();
    assert!(f.h.shortcut("Cmd+Z"));
    f.deliver();
    let undo = KeyPress::new(Key::Char('Z'), Mods::COMMAND);
    println!(
        "drag keys {:?}",
        f.app.model.keymap.keys_for_action("drag", "drag.cancel")
    );
    assert!(
        f.app
            .model
            .keymap
            .keys_for_action("drag", "drag.cancel")
            .contains(&undo)
    );
    assert!(
        f.s.alerts.is_empty(),
        "a parent's key is shadowed, not asked about"
    );
    let rows = f.app.shortcuts_shown().rows.clone();
    let cancel = rows.iter().find(|r| r.name == "Cancel the drag").unwrap();
    println!("notes {:?}", cancel.notes);
    assert!(cancel.notes.iter().any(|n| n.text == "shadows Undo"));
    snapshot_window_into(&mut f, win, "ZONUS_SETTINGS_SNAPSHOT", "-shortcuts-drag");

    click_shown(&mut f, win, Role::ComboBox, "Context");
    f.h.click_on(Role::MenuItemCheckBox, Some("All contexts"));
    f.deliver();
    let field = f.h.access().all(Role::TextInput)[0].clone();
    f.h.click(field.centre());
    f.h.type_text("bypass snap");
    f.deliver();
    let row = shown_containing(&mut f, win, Role::ListBoxOption, "Bypass snap");
    f.h.click(row.centre());
    f.deliver();
    click_shown(&mut f, win, Role::Button, "Change...");
    f.h.frame();
    assert!(f.h.shortcut("Cmd+Shift+Return"));
    f.deliver();
    let mods = f.app.model.keymap.gesture("snap.bypass");
    println!("snap.bypass {}", mods.description());
    assert_eq!(mods, Mods::COMMAND.with(Mods::SHIFT));
    snapshot_window_into(&mut f, win, "ZONUS_SETTINGS_SNAPSHOT", "-shortcuts-gesture");

    // The selection's toggle is read with the point tool in a lane click: it cannot take ⇧.
    let field = f.h.access().all(Role::TextInput)[0].clone();
    f.h.click(field.centre());
    f.h.frame();
    for _ in 0.."bypass snap".len() {
        f.h.key(zonus_ui::NamedKey::Backspace);
    }
    f.h.type_text("selection");
    f.deliver();
    let row = shown_containing(
        &mut f,
        win,
        Role::ListBoxOption,
        "Add to or take from the selection",
    );
    f.h.click(row.centre());
    f.deliver();
    let before = f.app.model.keymap.gesture("select.toggle");
    click_shown(&mut f, win, Role::Button, "Change...");
    f.h.frame();
    assert!(f.h.shortcut("Shift+K"));
    f.deliver();
    let refused = f.s.alerts.last().expect("refused, with a reason");
    println!("refused: {}", refused.text);
    assert!(refused.text.contains("Add or remove points"));
    assert_eq!(
        f.app.model.keymap.gesture("select.toggle"),
        before,
        "unchanged"
    );
}

/// A macro stops at a step a macro may not hold: the steps before it run, as one undo step, and
/// the status bar says where and why (C++ `runMacroCommand`).
#[test]
fn a_macro_stops_at_a_step_it_may_not_hold_and_says_so() {
    use zonus_app_core::commands::{ADD_TRACK, UNDO};
    let mut f = Fixture::new();
    let mut set = f.app.model.macros.clone();
    let id = set.add("Grow").unwrap();
    assert!(set.set_steps(id, vec![ADD_TRACK, UNDO, ADD_TRACK]));
    f.app.model.macros = set;
    let before = f.app.session.project.tracks().len();
    f.command(id);
    let after = f.app.session.project.tracks().len();
    println!("tracks {before} -> {after}");
    assert_eq!(
        after,
        before + 1,
        "the step before Undo ran, the one after it did not"
    );
    let main = f.app.views[0].0;
    f.h.set_window(main);
    f.h.frame();
    let status = vec![f.status()];
    println!("status {status:?}");
    assert!(
        status
            .iter()
            .any(|v| v.contains("\"Grow\" stopped at step 2 of 3")
                && v.contains("not allowed in a macro"))
    );
}

/// Settings > Toolbar's Icon... > Import...: an SVG picked is copied into the settings folder's
/// `icons/`, the chosen command shows it, and Icon... lists it under "Imported" from then on.
#[test]
fn an_imported_icon_is_kept_in_the_settings_folder_and_shown() {
    let root = std::env::temp_dir().join(format!("zonus-gui-icons-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    let settings = root.join("Zonus");
    std::fs::create_dir_all(&settings).unwrap();
    let picked = root.join("Star.svg");
    std::fs::write(
        &picked,
        r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24"><path d="M12 2l3 7h7l-6 4 2 8-6-5-6 5 2-8-6-4h7z" fill="#e0a020"/></svg>"##,
    )
    .unwrap();
    let mut f = Fixture::new();
    f.app.model.dir = Some(settings.clone());
    zonus_app_ui::icons::set_external_folder(Some(zonus_app_core::external_icons::folder(
        &settings,
    )));
    assert!(f.key("Cmd+,"));
    let win = settings_window(&f);
    f.h.set_window(win);
    f.h.frame();
    open_tab(&mut f, "Toolbar");
    // The first command row of the toolbar edited.
    let page = f.app.toolbar_shown();
    let row = page
        .rows
        .iter()
        .position(|r| !r.text.starts_with('<') && !r.text.contains("separator"))
        .unwrap();
    let label = page.rows[row].text.clone();
    let node =
        f.h.access()
            .all(Role::ListBoxOption)
            .into_iter()
            .find(|n| n.label() == Some(label.as_str()))
            .unwrap();
    f.h.click(node.centre());
    f.deliver();
    f.s.files.push_back(vec![picked.clone()]);
    click_shown(&mut f, win, Role::Button, "Icon...");
    f.h.click_on(Role::MenuItem, Some("Import..."));
    f.deliver();
    let copied = settings.join("icons").join("Star.svg");
    assert!(copied.is_file(), "copied into the settings folder");
    let tv = f.app.toolbar_shown();
    let zonus_app_core::command_surfaces::CommandItem::Command(id) =
        f.app.model.toolbars[tv.selected].items[row]
    else {
        panic!("row {row} is a command");
    };
    let key = f.app.model.command_icons.get(id).map(str::to_owned);
    println!("{label:?} ({id}) wears {key:?}");
    assert_eq!(key.as_deref(), Some("ext:Star.svg"));
    assert_eq!(f.app.toolbar_shown().imported_icons, ["ext:Star.svg"]);
    let icons: Vec<_> = f
        .app
        .toolbar_shown()
        .rows
        .iter()
        .map(|r| r.icon.clone())
        .collect();
    println!("the list's icons {icons:?}");
    assert_eq!(
        icons[row].as_deref(),
        Some("ext:Star.svg"),
        "its row wears it in the gutter"
    );
    let image = zonus_app_ui::icons::IconStore::default()
        .image(&mut f.h.ui, "ext:Star.svg")
        .unwrap();
    assert!(
        f.h.ui.image_keeps_colours(image),
        "drawn in its own colours, not the ink"
    );
    f.h.frame();
    click_shown(&mut f, win, Role::Button, "Icon...");
    let offered: Vec<String> =
        f.h.access()
            .all(Role::MenuItem)
            .into_iter()
            .filter_map(|n| n.label().map(str::to_owned))
            .collect();
    println!("Icon... offers {offered:?}");
    assert!(
        offered.iter().any(|l| l == "Imported"),
        "the import is offered at once"
    );
    f.key("Escape");
    let svg = zonus_app_ui::icons::IconStore::default()
        .image(&mut f.h.ui, "svg:play")
        .unwrap();
    assert!(
        !f.h.ui.image_keeps_colours(svg),
        "a bundled glyph takes the ink"
    );
    f.h.frame();
    snapshot_window_into(&mut f, win, "ZONUS_SETTINGS_SNAPSHOT", "-icon-gutter");
    let main = f.app.views[0].0;
    snapshot_window_into(&mut f, main, "ZONUS_SETTINGS_SNAPSHOT", "-imported-icon");
    let _ = std::fs::remove_dir_all(&root);
    zonus_app_ui::icons::set_external_folder(None);
}
