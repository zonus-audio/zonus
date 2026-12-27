//! Recovery driven as the app is: a crash after an edit, the next start's question, File > Recover
//! Unsaved, and what a save, a refusal and Discard All do to the list; a recording in a project never
//! saved comes back with its audio.

use super::*;
use std::time::Duration;
use zonus_app_core::recovery::QUIET;
use zonus_app_core::session::ProjectKind;

/// The app started on the settings folder `dir`, as `run` starts it.
fn start_on(dir: &Path, answers: &[Option<usize>]) -> Fixture {
    let mut f = Fixture::new();
    f.app.model.dir = Some(dir.to_path_buf());
    f.s.answers.extend(answers);
    f.app.start_recovery();
    f.with(|a, h| a.offer_recovery(h));
    f.h.frame();
    f
}

/// The unsaved state written, and the app gone without closing anything.
fn crash(mut f: Fixture) {
    let now = Instant::now();
    f.with(|a, h| a.pump_recovery(h, now));
    f.with(|a, h| a.pump_recovery(h, now + QUIET));
    f.app.recovery.as_ref().unwrap().wait_written();
    f.app.session.keep_working_dir(true);
    drop(f);
    // The writer thread lets go of the entry's lock as it ends.
    std::thread::sleep(Duration::from_millis(100));
}

fn track_names(f: &Fixture) -> Vec<String> {
    let p = &f.app.session.project;
    p.tracks().into_iter().map(|t| p.track_name(t)).collect()
}

fn asked(f: &Fixture) -> bool {
    (f.s.alerts.iter()).any(|a| a.title == "Recover unsaved work?")
}

#[test]
fn work_a_crash_left_is_offered_recovered_and_cleared_by_a_save() {
    let dir = rig::scratch("recovery-save");
    let song = dir.join("Song.zproj");
    let mut f = start_on(&dir, &[]);
    assert!(!asked(&f), "nothing left behind");
    f.with(|a, h| a.write(h, &song, ProjectKind::Folder));
    f.command(commands::ADD_TRACK);
    let names = track_names(&f);
    std::thread::sleep(Duration::from_millis(20));
    crash(f);

    let mut f = start_on(&dir, &[Some(0)]);
    assert!(asked(&f));
    assert_eq!(track_names(&f), names, "the unsaved track is back");
    assert!(f.app.session.is_dirty());
    assert_eq!(f.app.model.recoverable.len(), 1, "until it is saved");
    assert!(f.key("Cmd+S"));
    assert!(f.s.save_dialogs.is_empty(), "written where it was");
    assert!(f.app.model.recoverable.is_empty() && !f.app.session.is_dirty());
    let saved = Session::open(&song).unwrap();
    assert_eq!(
        saved.project.tracks().len(),
        f.app.session.project.tracks().len()
    );
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn later_leaves_it_in_the_file_menu_until_it_is_discarded() {
    let dir = rig::scratch("recovery-menu");
    let mut f = start_on(&dir, &[]);
    f.command(commands::ADD_TRACK);
    let names = track_names(&f);
    crash(f);

    let f = start_on(&dir, &[Some(1)]);
    assert!(asked(&f) && track_names(&f) != names, "Later");
    drop(f);
    let mut f = start_on(&dir, &[]);
    assert!(!asked(&f), "asked once a crash");
    f.h.click_on(Role::MenuItem, Some("File"));
    f.deliver();
    f.h.click_on(Role::MenuItem, Some("Recover Unsaved"));
    f.deliver();
    let label = zonus_app_core::recovery::label(
        &f.app.model.recoverable[0],
        zonus_app_core::recovery::now_ms(),
    );
    f.h.click_on(Role::MenuItem, Some(label.as_str()));
    f.deliver();
    assert_eq!(track_names(&f), names);

    // Closed without a save: kept, for a person who only looked.
    f.s.answers.push_back(Some(1));
    f.command(commands::NEW_PROJECT);
    assert_eq!(f.app.model.recoverable.len(), 1);
    let discard = zonus_app_core::recovery::RecoveryChoice::DiscardAll;
    f.s.answers.push_back(Some(1));
    f.with(|a, h| a.recovery_choice(h, discard));
    assert_eq!(f.app.model.recoverable.len(), 1, "Keep");
    f.s.answers.push_back(Some(0));
    f.with(|a, h| a.recovery_choice(h, discard));
    assert!(f.app.model.recoverable.is_empty());
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn a_project_never_saved_comes_back_with_its_audio() {
    let dir = rig::scratch("recovery-audio");
    let mut f = start_on(&dir, &[]);
    rig::import_dc(&mut f, &dir, 0.5, 0.25);
    let id = f.app.session.project.root();
    crash(f);
    assert_eq!(
        zonus_model::recovery::folders_in_use(&zonus_model::recovery::root_in(&dir), None),
        [zonus_model::scratch_media::dir_for(id).join("media")],
        "what the startup cleanup spares"
    );

    let mut f = start_on(&dir, &[Some(0)]);
    assert!(f.app.session.project.missing_media().is_empty());
    let heard = rig::play_capture(&mut f, 8, 0);
    assert!(
        (rig::peak(&heard) - 0.5).abs() < 0.01,
        "{}",
        rig::peak(&heard)
    );
    // Saved, it lives in its bundle.
    let song = dir.join("New.zproj");
    f.s.saves.push_back(song.clone());
    f.command(commands::SAVE_PROJECT);
    f.with(|a, h| a.finish_saving(h));
    assert!(f.app.model.recoverable.is_empty());
    let media = std::fs::read_dir(song.join("media")).unwrap().count();
    assert_eq!(media, 1);
    zonus_model::scratch_media::discard(id);
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn dont_save_at_quit_leaves_nothing_to_recover() {
    let dir = rig::scratch("recovery-quit");
    let mut f = start_on(&dir, &[]);
    f.command(commands::ADD_TRACK);
    let now = Instant::now();
    f.with(|a, h| a.pump_recovery(h, now));
    f.with(|a, h| a.pump_recovery(h, now + QUIET));
    f.s.answers.push_back(Some(1));
    f.with(|a, h| a.quit(h));
    assert!(f.s.exited);
    drop(f);
    let f = start_on(&dir, &[]);
    assert!(!asked(&f) && f.app.model.recoverable.is_empty());
    let _ = std::fs::remove_dir_all(dir);
}
