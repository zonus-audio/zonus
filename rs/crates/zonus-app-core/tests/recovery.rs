//! When the open project's state is kept for recovery, when it goes, and what comes back.

use std::path::PathBuf;
use std::time::{Duration, Instant};

use zonus_app_core::recovery::{self, AT_MOST, QUIET, Recovery, RecoveryChoice};
use zonus_app_core::session::{ProjectKind, Session};
use zonus_box::Uuid;

const SR: f64 = 48000.0;

fn scratch(name: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("zonus-recovery-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

/// Pumped until the state is on disk; the app then dies: nothing is told to clean up.
fn keep_and_crash(settings: &std::path::Path, s: &Session) {
    let mut r = Recovery::start(settings).unwrap();
    let t = Instant::now();
    r.pump(s, t);
    r.pump(s, t + QUIET);
    r.wait_written();
    assert_eq!(r.take_failure(), None);
    assert!(r.list().is_empty(), "the open project is not offered");
    // The writer ends with the channel, and its lock with it.
    drop(r);
    let gone = Instant::now() + Duration::from_secs(10);
    while Recovery::start(settings).unwrap().list().is_empty() && Instant::now() < gone {
        std::thread::sleep(Duration::from_millis(5));
    }
}

#[test]
fn a_state_waits_for_a_pause_but_not_for_ever() {
    let dir = scratch("pace");
    let mut r = Recovery::start(&dir).unwrap();
    let mut s = Session::untitled(SR, 24);
    let t = Instant::now();
    assert_eq!(r.pump(&s, t), None, "nothing unsaved");
    s.project.add_track("A", Uuid::nil());
    assert_eq!(r.pump(&s, t), Some(t + QUIET));
    // An edit a second: never quiet, written all the same.
    let mut written_after = None;
    for i in 1..=20 {
        s.project.add_track("B", Uuid::nil());
        let now = t + Duration::from_secs(i);
        if r.pump(&s, now).is_none() {
            written_after = Some(now - t);
            break;
        }
    }
    assert_eq!(written_after, Some(AT_MOST));
    r.wait_written();
    let later = t + Duration::from_secs(60);
    assert_eq!(r.pump(&s, later), None, "no change, nothing to write");
    r.finish();
    assert!(
        Recovery::start(&dir).unwrap().list().is_empty(),
        "closed by the person: nothing left"
    );
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn a_lost_project_comes_back_and_its_save_clears_it() {
    let dir = scratch("back");
    let song = dir.join("Song.zproj");
    let mut s = Session::untitled(SR, 24);
    s.save(&song, ProjectKind::Folder, SR).unwrap();
    s.project.add_track("Unsaved", Uuid::nil());
    // The state is written after the save, not within the same millisecond.
    std::thread::sleep(Duration::from_millis(20));
    keep_and_crash(&dir, &s);
    drop(s);

    let mut r = Recovery::start(&dir).unwrap();
    let states = r.list();
    assert_eq!(states.len(), 1);
    assert_eq!(r.offer(&states).len(), 1, "offered");
    assert!(r.offer(&states).is_empty(), "once");
    let mut back = Session::recover(&states[0]).unwrap();
    assert!(back.is_dirty() && back.name() == "Song");
    assert_eq!(back.save_path(), Some(&(song.clone(), ProjectKind::Folder)));
    let names: Vec<String> = (back.project.tracks().into_iter())
        .map(|t| back.project.track_name(t))
        .collect();
    assert!(names.contains(&"Unsaved".to_string()), "{names:?}");

    // Closed without a save: still there. Saved: gone.
    r.opened_from(states[0].clone(), &back);
    assert_eq!(r.pump(&back, Instant::now()), None, "the state holds it");
    r.closed();
    assert_eq!(r.list().len(), 1);
    r.opened_from(states[0].clone(), &back);
    back.save(&song, ProjectKind::Folder, SR).unwrap();
    r.saved();
    assert!(r.list().is_empty());
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn a_project_saved_since_is_not_silently_overwritten() {
    let dir = scratch("newer");
    let song = dir.join("Song.zproj");
    let mut s = Session::untitled(SR, 24);
    s.save(&song, ProjectKind::Folder, SR).unwrap();
    s.project.add_track("Unsaved", Uuid::nil());
    std::thread::sleep(Duration::from_millis(20));
    keep_and_crash(&dir, &s);
    std::thread::sleep(Duration::from_millis(20));
    Session::open(&song)
        .unwrap()
        .save(&song, ProjectKind::Folder, SR)
        .unwrap();
    let states = Recovery::start(&dir).unwrap().list();
    let back = Session::recover(&states[0]).unwrap();
    assert_eq!(back.save_path(), None, "Save asks where");
    assert_eq!(back.name(), "Song");
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn an_archive_comes_back_from_its_unpacked_folder_or_the_archive() {
    let dir = scratch("archive");
    let song = dir.join("Song.zonus");
    let mut s = Session::untitled(SR, 24);
    s.save(&song, ProjectKind::Archive, SR).unwrap();
    s.project.add_track("Unsaved", Uuid::nil());
    keep_and_crash(&dir, &s);
    let work = s.working_dir().unwrap().to_path_buf();
    s.keep_working_dir(true); // a crash runs no destructor
    drop(s);

    let states = Recovery::start(&dir).unwrap().list();
    let back = Session::recover(&states[0]).unwrap();
    assert_eq!(back.working_dir(), Some(work.as_path()));
    drop(back);
    assert!(work.is_dir(), "closed unsaved: the state still needs it");

    std::fs::remove_dir_all(&work).unwrap(); // the system emptied its temp folder
    let back = Session::recover(&states[0]).unwrap();
    let again = back.working_dir().unwrap().to_path_buf();
    assert!(again != work && again.is_dir(), "unpacked again");
    assert_eq!(back.project.tracks().len(), 2, "with the unsaved track");
    drop(back);
    assert!(!again.exists(), "its own, so it goes with it");
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn the_menu_ids_and_ages() {
    assert_eq!(
        recovery::choice_of(recovery::RECOVER_BASE + 2),
        Some(RecoveryChoice::Open(2))
    );
    assert_eq!(
        recovery::choice_of(recovery::RECOVER_DISCARD),
        Some(RecoveryChoice::DiscardAll)
    );
    assert_eq!(recovery::choice_of(recovery::RECOVER_BASE + 20), None);
    assert_eq!(
        zonus_app_core::recent_projects::choice_of(recovery::RECOVER_BASE),
        None
    );
    let min = 60_000;
    assert_eq!(recovery::age(0, 30_000), "less than a minute ago");
    assert_eq!(recovery::age(0, min), "1 minute ago");
    assert_eq!(recovery::age(0, 125 * min), "2 hours ago");
    assert_eq!(recovery::age(0, 49 * 60 * min), "2 days ago");
    assert_eq!(recovery::age(min, 0), "less than a minute ago");
}

/// The other half of the next test, run in a process of its own: edits, keeps the state, aborts.
#[test]
#[ignore = "run by a_process_that_aborts_leaves_its_work"]
fn child_that_aborts() {
    let dir = PathBuf::from(std::env::var_os("ZONUS_TEST_RECOVERY_DIR").unwrap());
    let mut s = Session::untitled(SR, 24);
    let media = dir.join("media");
    s.project.set_media_folders(&media, &dir.join("peaks"));
    s.project.add_track("Unsaved", Uuid::nil());
    let mut r = Recovery::start(&dir).unwrap();
    let t = Instant::now();
    r.pump(&s, t);
    r.pump(&s, t + QUIET);
    r.wait_written();
    std::process::abort();
}

#[test]
fn a_process_that_aborts_leaves_its_work() {
    let dir = scratch("abort");
    let status = std::process::Command::new(std::env::current_exe().unwrap())
        .args(["recovery::child_that_aborts", "--exact", "--ignored"])
        .env("ZONUS_TEST_RECOVERY_DIR", &dir)
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .status()
        .unwrap();
    assert!(!status.success(), "it went down");
    let r = Recovery::start(&dir).unwrap();
    let states = r.list();
    assert_eq!(states.len(), 1, "the lock went with the process");
    let back = Session::recover(&states[0]).unwrap();
    assert_eq!(back.name(), "Untitled");
    assert_eq!(back.project.tracks().len(), 2);
    // What a save into that folder must not sweep.
    assert!(r.needs(&dir.join("media")) && !r.needs(&dir.join("peaks")));
    let _ = std::fs::remove_dir_all(dir);
}
