//! The Settings window's questions in the app's own dialog (lane A's `MessageDialog`, the person's
//! wish): asked over the Settings window, not the main one behind it, and nothing done until a
//! button answers -- Shortcuts' Reset to Defaults and Macros' Delete.

use super::settings::{click_shown, open_tab, settings_window};
use super::*;
use zonus_app_core::commands::UNDO;

/// A click whose question the test answers itself, by pressing the dialog's button.
fn click_unanswered(f: &mut Fixture, win: WindowKey, label: &str) {
    let node =
        f.h.access()
            .all(Role::Button)
            .into_iter()
            .filter(|n| n.label() == Some(label))
            .find(|n| f.h.ui.hit_test(win, n.centre()) == Some(n.widget()))
            .unwrap_or_else(|| panic!("no {label:?} shown"));
    f.h.click(node.centre());
    let actions = f.h.take_actions();
    let mut host = TestHost {
        h: &mut f.h,
        s: &mut f.s,
    };
    f.app.actions(&mut host, actions);
    f.h.frame();
}

/// The open question's dialog, which must be in `win`.
fn asked_in(f: &mut Fixture, win: WindowKey, title: &str) {
    assert_eq!(f.app.questions.len(), 1, "waiting for the answer");
    let dialog = f.app.questions[0].0;
    assert_eq!(
        f.h.ui.window_of(dialog),
        Some(win),
        "over the Settings window"
    );
    f.h.access().get(Role::Dialog, Some(title));
}

#[test]
fn the_settings_questions_are_asked_over_the_settings_window() {
    let mut f = Fixture::new();
    let undo = f.app.model.keymap.keys_for(UNDO)[0];
    f.app.model.keymap.remove(UNDO, &undo);
    assert!(f.key("Cmd+,"));
    let win = settings_window(&f);
    f.h.set_window(win);
    f.h.frame();

    click_unanswered(&mut f, win, "Reset to Defaults");
    asked_in(&mut f, win, "Reset to defaults");
    click_shown(&mut f, win, Role::Button, "Cancel");
    assert!(f.app.questions.is_empty());
    assert!(
        !f.app.model.keymap.keys_for(UNDO).contains(&undo),
        "Cancel: nothing reset"
    );
    click_unanswered(&mut f, win, "Reset to Defaults");
    click_shown(&mut f, win, Role::Button, "Reset");
    assert!(
        f.app.model.keymap.keys_for(UNDO).contains(&undo),
        "Reset: Undo's key back"
    );

    open_tab(&mut f, "Macros");
    click_shown(&mut f, win, Role::Button, "New");
    assert_eq!(f.app.model.macros.all().len(), 1);
    click_unanswered(&mut f, win, "Delete");
    let title = f.s.alerts.last().unwrap().title.clone();
    println!("asked {title:?}");
    asked_in(&mut f, win, &title);
    assert_eq!(f.app.model.macros.all().len(), 1, "not until answered");
    click_shown(&mut f, win, Role::Button, "Delete");
    assert!(f.app.model.macros.all().is_empty(), "deleted");
}

/// The dialog in each built-in theme, rendered into `ZONUS_SETTINGS_SNAPSHOT` for a look.
#[test]
fn the_question_dialog_wears_each_built_in_theme() {
    for id in ["dark", "light", "high-contrast"] {
        let mut model = zonus_app_core::shell_model::ShellModel::load(None);
        model.settings.theme = id.into();
        let mut f = Fixture::with_model(model);
        assert!(f.key("Cmd+,"));
        let win = settings_window(&f);
        f.h.set_window(win);
        f.h.frame();
        click_unanswered(&mut f, win, "Reset to Defaults");
        asked_in(&mut f, win, "Reset to defaults");
        snapshot_window_into(
            &mut f,
            win,
            "ZONUS_SETTINGS_SNAPSHOT",
            &format!("-question-{id}"),
        );
        click_shown(&mut f, win, Role::Button, "Cancel");
        assert!(f.app.questions.is_empty());
    }
}
