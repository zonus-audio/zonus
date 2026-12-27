//! Save on the project the app opened, through the key the person presses (⌘S): a folder bundle and
//! an archive are written where they were opened, with no panel; and the modified mark follows an edit, stays after its
//! undo (as C++ marks any graph change, `src/app/MainComponent.cpp:237`), and only a save clears it.

use super::*;
use zonus_app_core::session::{ProjectKind, Session};

/// The names of the tracks a saved project holds, read from disk.
fn track_names(path: &Path) -> Vec<String> {
    let s = Session::open(path).unwrap();
    (s.project.tracks().into_iter())
        .map(|t| s.project.track_name(t))
        .collect()
}

#[test]
fn save_on_an_opened_archive_writes_it_in_place_with_no_panel() {
    let Some((dir, copy)) = corpus_copy("audio-plain.zproj", "save-archive") else {
        return;
    };
    let archive = dir.join("song.zonus");
    let mut f = Fixture::new();
    f.with(|a, _| a.open_path(&copy)).unwrap();
    f.s.saves.push_back(archive.clone());
    f.command(commands::SAVE_PROJECT_AS_ARCHIVE);
    assert!(archive.is_file(), "the archive written once, by Save As");
    f.with(|a, _| a.open_path(&archive)).unwrap();
    assert_eq!(
        f.app.session.save_path().map(|(p, k)| (p.clone(), *k)),
        Some((archive.clone(), ProjectKind::Archive)),
        "opened from the archive, Save writes there"
    );

    let before = track_names(&archive).len();
    f.command(commands::ADD_TRACK);
    f.s.alerts.clear();
    let asked = f.s.save_dialogs.len();
    assert!(f.key("Cmd+S"));
    assert_eq!(
        f.s.save_dialogs.len(),
        asked,
        "no panel asked: {} dialogs",
        f.s.save_dialogs.len()
    );
    assert!(f.s.alerts.is_empty(), "no alert: {:?}", f.s.alerts);
    let after = track_names(&archive).len();
    let app_tracks = f.app.session.project.tracks().len();
    assert_eq!(
        after,
        before + 1,
        "the archive's tracks: {before} before the Save, {after} after; the app has {app_tracks}"
    );
    assert!(!f.app.session.is_dirty(), "saved");
    let _ = std::fs::remove_dir_all(dir);
}

/// C++ `project.onChanged` marks the project dirty on any graph change, an undo included, and only a
/// save makes it clean again: so undo does not clear the mark (`Session::is_dirty`, the history
/// mark's epoch). This pins that rule through Edit > Undo's path and the title.
#[test]
fn an_edit_marks_the_project_modified_and_only_a_save_clears_it() {
    let Some((dir, copy)) = corpus_copy("audio-plain.zproj", "modified-mark") else {
        return;
    };
    let mut f = Fixture::new();
    f.with(|a, _| a.open_path(&copy)).unwrap();
    let clean = f.app.session.title();
    assert!(!f.app.session.is_dirty(), "opened: clean ({clean})");

    f.command(commands::ADD_TRACK);
    assert!(
        f.app.session.is_dirty(),
        "the edit marks it: {}",
        f.app.session.title()
    );
    assert!(
        f.app.session.title().starts_with('\u{2022}'),
        "the title's dot: {}",
        f.app.session.title()
    );

    f.command(commands::UNDO);
    assert!(
        f.app.session.is_dirty(),
        "undo is a change too, as C++ counts it: {}",
        f.app.session.title()
    );

    assert!(f.key("Cmd+S"));
    assert!(!f.app.session.is_dirty(), "a save clears it");
    assert_eq!(
        f.app.session.title(),
        clean,
        "the title is the clean one again"
    );
    assert_eq!(
        f.s.titles.last().map(String::as_str),
        Some(clean.as_str()),
        "the window shows it: {:?}",
        f.s.titles
    );
    let _ = std::fs::remove_dir_all(dir);
}
