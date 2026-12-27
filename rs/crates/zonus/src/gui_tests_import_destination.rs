//! The Import Audio dialog (C++ `ImportDestinationDialog`), driven as the app is: File > Import
//! with several files opens it in a window of its own, one file asks nothing, it opens on the
//! destination confirmed last, Import places the files and keeps the choice in `ui.json`, and
//! Cancel, Escape and closing the window import nothing and keep nothing.

use super::import::{finish_import, tone};
use super::*;
use zonus_app_core::ui_settings::UiSettings;
use zonus_ui::accesskit::Toggled;

/// A fixture with a track "Vox" selected, a folder for `ui.json` and `n` tones to import.
struct Case {
    f: Fixture,
    dir: PathBuf,
    files: Vec<PathBuf>,
    track: zonus_box::Uuid,
}

impl Case {
    fn new(tag: &str, n: usize, stored: i32) -> Self {
        let dir =
            std::env::temp_dir().join(format!("zonus-importdest-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let mut f = Fixture::new();
        let rate = f.app.audio.rate() as u32;
        let files: Vec<PathBuf> = (0..n).map(|i| dir.join(format!("f{i}.wav"))).collect();
        for w in &files {
            tone(w, rate);
        }
        let track = f
            .app
            .session
            .project
            .add_track("Vox", zonus_box::Uuid::nil());
        f.app.view.select_track(Some(track));
        f.with(|a, h| a.refresh_arrangement(h.ui()));
        f.app.model.dir = Some(dir.clone());
        f.app.model.settings.import_destination = stored;
        Self {
            f,
            dir,
            files,
            track,
        }
    }

    /// File > Import with every file chosen.
    fn import(&mut self) {
        self.f.s.files.push_back(self.files.clone());
        self.f.command(commands::IMPORT_AUDIO);
        self.f.deliver();
    }

    fn dialog(&self) -> Option<WindowKey> {
        self.f.app.import_dialog.window()
    }

    /// The dialog's window made the one the harness drives; the main one to go back to.
    fn in_dialog(&mut self) -> WindowKey {
        let main = self.f.h.window;
        let win = self.dialog().expect("the dialog is open");
        self.f.h.set_window(win);
        self.f.h.frame();
        main
    }

    /// The labels of the options that are on.
    fn on(&mut self) -> Vec<String> {
        (self.f.h.access().all(Role::RadioButton).into_iter())
            .filter(|n| n.node.toggled() == Some(Toggled::True))
            .filter_map(|n| n.label().map(str::to_string))
            .collect()
    }

    fn press(&mut self, role: Role, label: &str) {
        self.f.h.click_on(role, Some(label));
        self.f.deliver();
    }

    fn back_to(&mut self, main: WindowKey) {
        self.f.h.set_window(main);
        self.f.h.frame();
    }

    fn stored_on_disk(&self) -> i32 {
        UiSettings::load(&self.dir).0.import_destination
    }

    fn clips(&self) -> usize {
        self.f.app.session.project.clip_ids(self.track).len()
    }

    fn finish(self) {
        zonus_model::scratch_media::discard(self.f.app.session.project.root());
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

/// The dialog a drop or an import opened, answered as a person does: `option` chosen, Import
/// pressed; the harness is left on the main window.
pub(super) fn choose_and_import(f: &mut Fixture, option: &str) {
    let main = f.h.window;
    let win = f
        .app
        .import_dialog
        .window()
        .expect("the Import Audio dialog is open");
    f.h.set_window(win);
    f.h.frame();
    f.h.click_on(Role::RadioButton, Some(option));
    f.deliver();
    f.h.click_on(Role::Button, Some("Import"));
    f.deliver();
    f.h.set_window(main);
    f.h.frame();
}

#[test]
fn several_files_ask_in_a_dialog_of_their_own_and_one_file_asks_nothing() {
    let mut one = Case::new("one", 1, 0);
    one.import();
    assert_eq!(one.dialog(), None, "one file: no dialog");
    assert!(
        one.f.s.alerts.is_empty(),
        "nor a message box: {:?}",
        one.f.s.alerts
    );
    finish_import(&mut one.f);
    assert_eq!(one.clips(), 1, "the one file went onto the track");
    one.finish();

    let mut two = Case::new("two", 2, 0);
    two.import();
    assert!(two.dialog().is_some(), "several files: the dialog opened");
    assert!(
        two.f.s.alerts.is_empty(),
        "not as a message box: {:?}",
        two.f.s.alerts
    );
    let spec = two.f.s.opened.last().expect("a window opened").clone();
    assert_eq!(spec.title, "Import Audio");
    two.in_dialog();
    let win = two.dialog().unwrap();
    super::fx::snapshot_window_if_asked(&mut two.f, win, "-import-audio");
    let outline = two.f.h.access().outline();
    for text in [
        "Import 2 audio files",
        "One new track per file",
        "Takes in one comp",
        "One after another",
        "Import",
        "Cancel",
    ] {
        assert!(outline.contains(text), "{text:?} missing from:\n{outline}");
    }
    assert_eq!(two.clips(), 0, "nothing is placed before the answer");
    two.finish();
}

#[test]
fn the_dialog_offers_the_stored_destination_first_and_limits_a_wild_value() {
    for (stored, expect) in [
        (0, "One new track per file"),
        (1, "Takes in one comp"),
        (2, "One after another"),
        (7, "One after another"),
        (-3, "One new track per file"),
    ] {
        let mut c = Case::new(&format!("open{}", stored + 10), 2, stored);
        c.import();
        c.in_dialog();
        let on = c.on();
        println!("stored {stored}: on {on:?}, expected {expect:?}");
        assert_eq!(on, [expect.to_string()], "stored {stored}");
        c.finish();
    }
}

#[test]
fn import_places_the_files_as_chosen_and_keeps_the_choice_through_a_restart() {
    let mut c = Case::new("takes", 2, 0);
    c.import();
    let main = c.in_dialog();
    c.press(Role::RadioButton, "Takes in one comp");
    assert_eq!(c.on(), ["Takes in one comp".to_string()]);
    assert_eq!(
        c.f.app.model.settings.import_destination, 0,
        "kept only on Import"
    );
    c.press(Role::Button, "Import");
    c.back_to(main);
    assert_eq!(c.dialog(), None, "the dialog closed");
    finish_import(&mut c.f);
    let p = &c.f.app.session.project;
    let groups = p.comp_group_ids(c.track);
    assert_eq!(groups.len(), 1, "Takes: one comp group on the track");
    assert_eq!(p.take_ids(groups[0]).len(), 2, "a take per file");
    println!(
        "in memory {}, on disk {}",
        c.f.app.model.settings.import_destination,
        c.stored_on_disk()
    );
    assert_eq!(c.f.app.model.settings.import_destination, 1);
    assert_eq!(
        c.stored_on_disk(),
        1,
        "ui.json holds it: a restart reads it"
    );

    // The next import opens on it; a fresh app reading the file would too.
    let (reread, _) = UiSettings::load(&c.dir);
    assert_eq!(
        zonus_app_core::import_questions::stored_destination(&reread),
        zonus_model::project::ImportDestination::CompTakes
    );
    c.import();
    c.in_dialog();
    assert_eq!(c.on(), ["Takes in one comp".to_string()], "offered first");
    c.finish();
}

#[test]
fn return_imports_with_the_option_shown() {
    let mut c = Case::new("return", 2, 2);
    c.import();
    let main = c.in_dialog();
    c.f.h.key(zonus_ui::NamedKey::Enter);
    c.f.deliver();
    c.back_to(main);
    assert_eq!(c.dialog(), None, "Return closed the dialog");
    finish_import(&mut c.f);
    let n = c.clips();
    println!("clips on the track after Return: {n}");
    assert_eq!(n, 2, "One after another: two clips on the track");
    assert_eq!(c.stored_on_disk(), 2);
    c.finish();
}

#[test]
fn cancel_escape_and_closing_the_window_import_nothing_and_keep_nothing() {
    for how in ["Cancel", "Escape", "Close"] {
        let mut c = Case::new(&format!("cancel-{how}"), 2, 0);
        c.import();
        let main = c.in_dialog();
        c.press(Role::RadioButton, "One after another");
        match how {
            "Cancel" => c.press(Role::Button, "Cancel"),
            "Escape" => {
                c.f.h.key(zonus_ui::NamedKey::Escape);
                c.f.deliver();
            }
            _ => {
                let win = c.dialog().unwrap();
                c.f.with(|a, h| a.close_requested(h, win));
            }
        }
        c.back_to(main);
        assert_eq!(c.dialog(), None, "{how}: the dialog closed");
        assert!(c.f.app.import.is_none(), "{how}: no import started");
        finish_import(&mut c.f);
        assert_eq!(c.clips(), 0, "{how}: nothing placed");
        assert_eq!(
            c.f.app.model.settings.import_destination, 0,
            "{how}: nothing kept"
        );
        assert_eq!(c.stored_on_disk(), 0, "{how}: ui.json untouched");
        assert!(!c.dir.join("ui.json").exists(), "{how}: no ui.json written");
        c.finish();
    }
}
