//! File > Open Recent driven as the app is: a project opened through Open comes first in the list
//! and in `ui.json`; cancelling the chooser opens nothing; the list's entry opens it again; one that
//! has moved is offered for removal; Clear empties it. The menu shows the list only once it has
//! something.

use super::*;
use zonus_app_core::recent_projects::{RECENT_CLEAR, RecentChoice};
use zonus_app_core::ui_settings::UiSettings;

#[test]
fn open_recent_reopens_a_project_forgets_a_moved_one_and_clears() {
    let Some((dir, copy)) = corpus_copy("audio-plain.zproj", "recent") else {
        return;
    };
    let settings = dir.join("settings");
    let mut f = Fixture::new();
    f.app.model.dir = Some(settings.clone());

    // Nothing opened yet: no Open Recent to offer.
    f.h.click_on(Role::MenuItem, Some("File"));
    f.deliver();
    assert!(
        f.h.access()
            .find(Role::MenuItem, Some("Open Recent"))
            .is_none()
    );
    f.h.key(zonus_ui::NamedKey::Escape);
    f.deliver();

    // The chooser cancelled: nothing opened, nothing said.
    let said = |f: &mut Fixture| f.status().starts_with("Opened");
    f.command(commands::OPEN_PROJECT);
    assert!(!said(&mut f), "no \"Opened\" for a cancelled chooser");
    assert!(f.app.session.opened_from().is_none());
    assert!(f.app.model.settings.recent_projects.is_empty());

    f.s.folders.push_back(copy.clone());
    f.command(commands::OPEN_PROJECT);
    assert!(said(&mut f), "the status says it opened");
    assert_eq!(f.app.session.opened_from(), Some(copy.as_path()));
    let p = copy.to_string_lossy().into_owned();
    assert_eq!(
        f.app.model.settings.recent_projects,
        std::slice::from_ref(&p)
    );
    assert_eq!(
        UiSettings::load(&settings).0.recent_projects,
        std::slice::from_ref(&p),
        "kept in ui.json"
    );

    // Another project, then the recent entry from the File menu: the first one again.
    f.command(commands::NEW_PROJECT);
    assert!(f.app.session.opened_from().is_none());
    f.h.click_on(Role::MenuItem, Some("File"));
    f.deliver();
    f.h.click_on(Role::MenuItem, Some("Open Recent"));
    f.deliver();
    let label = zonus_app_core::recent_projects::label(&p);
    f.h.click_on(Role::MenuItem, Some(label.as_str()));
    f.deliver();
    assert_eq!(f.app.session.opened_from(), Some(copy.as_path()));

    // A project that has moved: offered for removal, and removed on Remove.
    let gone = dir.join("Gone.zproj").to_string_lossy().into_owned();
    f.app.model.settings.recent_projects.insert(0, gone.clone());
    f.s.answers.push_back(Some(0));
    f.with(|a, h| a.recent_choice(h, RecentChoice::Open(0)));
    assert_eq!(
        f.s.alerts.last().map(|a| a.title.as_str()),
        Some("Project not found")
    );
    assert_eq!(f.app.model.settings.recent_projects, [p]);

    assert_eq!(
        zonus_app_core::recent_projects::choice_of(RECENT_CLEAR),
        Some(RecentChoice::Clear)
    );
    f.with(|a, h| a.recent_choice(h, RecentChoice::Clear));
    assert!(UiSettings::load(&settings).0.recent_projects.is_empty());
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn quit_from_the_menu_asks_about_unsaved_changes() {
    let mut f = Fixture::new();
    f.app.session.mark_dirty();
    f.s.answers.push_back(Some(2));
    f.with(|a, h| a.quit(h));
    assert_eq!(f.s.alerts.last().unwrap().title, "Save changes?");
    assert!(!f.s.exited, "Cancel: still running");
    f.s.answers.push_back(Some(1));
    f.with(|a, h| a.quit(h));
    assert!(f.s.exited, "Don't Save: the app ends");
}

#[test]
fn the_save_question_is_the_apps_own_dialog_and_its_button_answers_it() {
    let mut f = Fixture::new();
    f.app.session.mark_dirty();
    // Quit asks; nothing answers until the dialog's button is pressed.
    {
        let mut host = TestHost {
            h: &mut f.h,
            s: &mut f.s,
        };
        f.app.quit(&mut host);
    }
    f.h.frame();
    assert_eq!(f.app.questions.len(), 1, "waiting for the answer");
    assert!(!f.s.exited);
    f.h.access().get(Role::Dialog, Some("Save changes?"));
    f.h.click_on(Role::Button, Some("Don't Save"));
    f.deliver();
    assert!(f.app.questions.is_empty(), "answered");
    assert!(
        f.s.exited,
        "Don't Save, pressed in the dialog: the app ends"
    );
}

#[test]
fn open_takes_a_bundles_project_json_as_the_bundle() {
    let Some((dir, copy)) = corpus_copy("audio-plain.zproj", "open-json") else {
        return;
    };
    let mut f = Fixture::new();
    // What a chooser that cannot pick folders (Linux, Windows) offers for a bundle.
    f.s.folders.push_back(copy.join("project.json"));
    f.command(commands::OPEN_PROJECT);
    assert!(
        f.s.alerts.is_empty(),
        "{:?}",
        f.s.alerts.last().map(|a| a.text.clone())
    );
    assert_eq!(
        f.app.session.opened_from(),
        Some(copy.as_path()),
        "the bundle opened"
    );
    let _ = std::fs::remove_dir_all(dir);
}

/// The person's report (2026-10-25): File > Import Audio left the File menu on the screen over the
/// file chooser. A menu's choice now waits until the menu is gone -- an idle turn, in which the
/// run loop closes its popup, and a frame presented after it.
#[test]
fn a_menu_choice_is_carried_out_once_the_menu_is_off_the_screen() {
    let mut f = Fixture::new();
    f.app.menu_defer.on = true;
    assert!(
        f.app
            .model
            .layout
            .is_shown(zonus_app_core::dock_layout::MIXER)
    );
    f.h.click_on(Role::MenuItem, Some("View"));
    f.deliver();
    f.h.click_on(Role::MenuItemCheckBox, Some("Show Mixer"));
    f.deliver();
    let shown = |f: &Fixture| {
        f.app
            .model
            .layout
            .is_shown(zonus_app_core::dock_layout::MIXER)
    };
    assert!(shown(&f), "not while the menu may still be up");
    let wait = f.with(|a, h| a.run_deferred_menu_choices(h, Instant::now()));
    assert!(
        wait.is_some() && shown(&f),
        "an idle turn: the popup closes after it"
    );
    f.app.menu_frame_presented();
    let wait = f.with(|a, h| a.run_deferred_menu_choices(h, Instant::now()));
    assert!(
        wait.is_none() && !shown(&f),
        "a frame without the menu presented: the choice is carried out"
    );
}

/// A macro run through the app (C++ `runMacroCommand`): its steps in order as one undo step; and
/// greyed, so not run, while its first step cannot run.
#[test]
fn a_macro_runs_its_steps_as_one_undo_step_and_waits_on_its_first() {
    use zonus_app_core::macros::MacroSet;
    let mut f = Fixture::new();
    let mut set = MacroSet::default();
    let m = set.add("Two Tracks").unwrap();
    assert!(set.set_steps(m, vec![commands::ADD_TRACK, commands::ADD_TRACK]));
    f.app.store_macros(set);
    let tracks = |f: &Fixture| f.app.session.project.tracks().len();
    let before = tracks(&f);
    assert!(f.app.command_enabled(m), "its first step can run");
    f.command(m);
    assert_eq!(tracks(&f), before + 2, "both steps ran");
    f.command(commands::UNDO);
    assert_eq!(tracks(&f), before, "as one undo step");

    let mut set = f.app.model.macros.clone();
    let copy = set.add("Copy First").unwrap();
    assert!(set.set_steps(copy, vec![commands::COPY_CLIPS, commands::ADD_TRACK]));
    f.app.store_macros(set);
    assert!(
        !f.app.command_enabled(copy),
        "nothing selected to copy: greyed by its first step"
    );
    f.command(copy);
    assert_eq!(tracks(&f), before, "not run");
}
