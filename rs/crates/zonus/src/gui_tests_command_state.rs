//! Whether a command can run now, driven as the app is (lane I, C++ `getCommandInfo`'s
//! `setActive`): the Edit menu greys Undo while there is nothing to undo, the toolbar dims its
//! button, and a macro step that cannot run when its turn comes stops the run and says so.

use super::*;
use zonus_app_core::commands::{ADD_TRACK, COALESCE_VCA, DETECT_TEMPO, UNDO};

/// Whether the node of `role` whose label starts with `label` ("Undo", "Undo Add Track") is
/// greyed.
fn disabled(f: &mut Fixture, role: Role, label: &str) -> Option<bool> {
    let found =
        f.h.access()
            .all(role)
            .into_iter()
            .find(|n| n.label().is_some_and(|l| l.starts_with(label)));
    found.map(|n| n.node.is_disabled())
}

#[test]
fn undo_is_greyed_in_the_menu_and_dimmed_on_the_toolbar_until_there_is_something_to_undo() {
    let mut f = Fixture::new();
    let main = f.app.main_window().unwrap();
    f.h.set_window(main);
    f.with(|a, h| a.idle(h.ui(), std::time::Instant::now()));
    f.h.frame();
    assert!(!f.app.command_enabled(UNDO), "nothing to undo");
    assert_eq!(
        disabled(&mut f, Role::Button, "Undo"),
        Some(true),
        "the toolbar's"
    );
    f.h.click_on(Role::MenuItem, Some("Edit"));
    f.deliver();
    assert_eq!(
        disabled(&mut f, Role::MenuItem, "Undo"),
        Some(true),
        "the menu's"
    );
    snapshot_window_into(&mut f, main, "ZONUS_SETTINGS_SNAPSHOT", "-greyed");
    f.h.click_on(Role::MenuItem, Some("Edit")); // closed again
    f.deliver();

    f.command(ADD_TRACK);
    f.with(|a, h| a.idle(h.ui(), std::time::Instant::now()));
    f.h.frame();
    assert!(f.app.command_enabled(UNDO), "a step to undo");
    assert_eq!(disabled(&mut f, Role::Button, "Undo"), Some(false));
    f.h.click_on(Role::MenuItem, Some("Edit"));
    f.deliver();
    assert_eq!(disabled(&mut f, Role::MenuItem, "Undo"), Some(false));
    snapshot_window_into(&mut f, main, "ZONUS_SETTINGS_SNAPSHOT", "-live");
}

#[test]
fn a_macro_stops_at_a_step_that_cannot_run_when_its_turn_comes() {
    let mut f = Fixture::new();
    let mut set = f.app.model.macros.clone();
    let id = set.add("Detect").unwrap();
    // Detect Tempo needs one selected clip, and there is none.
    assert!(set.set_steps(id, vec![ADD_TRACK, DETECT_TEMPO, ADD_TRACK]));
    f.app.model.macros = set;
    let before = f.app.session.project.tracks().len();
    f.command(id);
    let after = f.app.session.project.tracks().len();
    let status = f.status();
    println!("tracks {before} -> {after}; {status}");
    assert_eq!(
        after,
        before + 1,
        "the step before it ran, the one after it did not"
    );
    assert!(
        status.contains("\"Detect\" stopped at step 2 of 3")
            && status.contains("not available now"),
        "{status}"
    );
}

#[test]
fn coalesce_vca_is_live_only_on_a_vca_with_something_to_bake_in() {
    let mut f = Fixture::new();
    assert!(!f.app.command_enabled(COALESCE_VCA), "no track selected");
    let p = &mut f.app.session.project;
    let vca = p.add_vca_track("Group");
    let member = p.add_track("Member", zonus_box::Uuid::nil());
    f.app.view.select_track(Some(member));
    assert!(!f.app.command_enabled(COALESCE_VCA), "not a VCA");
    f.app.view.select_track(Some(vca));
    assert!(!f.app.command_enabled(COALESCE_VCA), "it controls nothing");
    let p = &mut f.app.session.project;
    p.assign_to_vca(member, vca);
    assert!(!f.app.command_enabled(COALESCE_VCA), "its fader at unity");
    f.app.session.project.set_track_gain(vca, 0.5);
    assert!(f.app.command_enabled(COALESCE_VCA));
}
