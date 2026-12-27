//! What a folder bundle keeps beside the project, through the app's own Save and Open: the
//! stretch-render cache written (or, declined, removed) on save, and a frozen flag with no render
//! behind it cleared on open.

use super::*;
use zonus_app_core::session::ProjectKind;
use zonus_box::Uuid;

#[test]
fn saving_a_folder_tends_its_render_cache_and_opening_it_clears_a_freeze_with_no_render() {
    let dir = std::env::temp_dir().join(format!("zonus-gui-{}-bundle", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let path = dir.join("song.zproj");
    let mut f = Fixture::new();
    let track = f.app.session.project.add_track("Gtr", Uuid::nil());
    f.app.session.project.set_track_frozen(track, true);
    // A stale cache from an earlier save, then caching declined: the save takes the disk back.
    let renders = path.join("renders");
    std::fs::create_dir_all(&renders).unwrap();
    std::fs::write(renders.join("index.json"), "[]").unwrap();
    f.app.session.project.set_caching_stretch_renders(false);
    let saved = f.with(|a, h| a.write(h, &path, ProjectKind::Folder));
    assert!(saved, "saved");
    assert!(
        !renders.exists(),
        "declined caching removes {}",
        renders.display()
    );

    f.with(|a, _| a.open_path(&path)).unwrap();
    let p = &f.app.session.project;
    let t = p
        .tracks()
        .into_iter()
        .find(|t| p.track_name(*t) == "Gtr")
        .expect("the track");
    let frozen = p
        .track_box(t)
        .map(|b| b.get(zonus_model::schema::key::FROZEN).to_bool());
    assert_eq!(frozen, Some(false), "no render on disk: not frozen");
    let _ = std::fs::remove_dir_all(&dir);
}

/// C++ `runWithDeferredProgress` ("Saving project..."): Save As into a new folder copies the media
/// in ahead, on a thread, behind a progress window with no Cancel; the save then writes a bundle
/// that holds every file it names, the peaks beside them.
#[test]
fn save_as_copies_the_media_ahead_behind_a_progress_window() {
    let Some((dir, copy)) = corpus_copy("audio-plain.zproj", "save-ahead") else {
        return;
    };
    let mut f = Fixture::new();
    f.with(|a, _| a.open_path(&copy)).unwrap();
    let to = dir.join("elsewhere.zproj");
    f.s.saves.push_back(to.clone());
    f.command(commands::SAVE_PROJECT_AS_FOLDER);
    let win = f
        .with(|a, h| a.show_save_progress(h))
        .expect("the media is being copied ahead");
    let spec = f.s.opened.last().unwrap().clone();
    assert_eq!(spec.title, "Saving project\u{2026}");
    f.h.set_window(win);
    f.h.frame();
    assert!(
        f.h.access().find(Role::Button, Some("Cancel")).is_none(),
        "no Cancel, as C++'s"
    );
    f.h.set_window(f.app.main_window().unwrap());
    f.with(|a, h| a.finish_saving(h));
    assert!(to.join("project.json").is_file(), "the save written");
    let names = f.app.session.project.referenced_media_names();
    assert!(!names.is_empty());
    for n in &names {
        assert!(to.join("media").join(n).is_file(), "{n} copied in");
    }
    let peaks = std::fs::read_dir(to.join("peaks"))
        .map(|d| d.count())
        .unwrap_or(0);
    assert!(peaks > 0, "the peaks came with them");
    let _ = std::fs::remove_dir_all(&dir);
}
