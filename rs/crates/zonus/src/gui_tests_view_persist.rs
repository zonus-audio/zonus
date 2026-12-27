//! The view state kept in the project, driven as the app is (lane I, C++
//! `persistViewStateIntoProject`): Save writes the selected track and the zoom into the project
//! and leaves no unsaved dot; Open brings them back, after a New that reset them.

use super::*;

#[test]
fn the_selected_track_and_the_zoom_come_back_with_the_project() {
    let dir = std::env::temp_dir().join(format!("zonus-gui-viewpersist-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let mut f = Fixture::new();
    f.command(commands::ADD_TRACK);
    f.command(commands::ADD_TRACK);
    let tracks = f.app.session.project.tracks();
    // The last added, not the first selected after an add.
    let second = *tracks.last().unwrap();
    println!("tracks {tracks:?}");
    f.app.view.select_track(Some(second));
    f.command(commands::ZOOM_IN_HORIZONTAL);
    f.command(commands::ZOOM_IN_VERTICAL);
    let zoom = (f.app.view.zoom_x(), f.app.view.zoom_y());
    println!("zoom {zoom:?}");
    assert!(zoom.0 > 1.0 && zoom.1 > 1.0);

    let main0 = f.app.main_window().unwrap();
    f.deliver();
    snapshot_window_into(&mut f, main0, "ZONUS_SETTINGS_SNAPSHOT", "-before-save");
    let path = dir.join("Song.zproj");
    f.s.saves.push_back(path.clone());
    assert!(f.key("Cmd+S"));
    assert!(path.join("project.json").is_file());
    let title = f.s.titles.last().cloned().unwrap_or_default();
    println!("title {title:?}");
    assert!(!title.starts_with('\u{2022}'), "saved: no unsaved dot");
    assert!(!f.app.session.is_dirty());

    f.command(commands::NEW_PROJECT);
    assert_eq!(f.app.view.selected_track(), None);
    assert_eq!((f.app.view.zoom_x(), f.app.view.zoom_y()), (1.0, 1.0));

    f.s.folders.push_back(path.clone());
    f.command(commands::OPEN_PROJECT);
    println!(
        "opened: {:?} zoom {} x {}",
        f.app.view.selected_track(),
        f.app.view.zoom_x(),
        f.app.view.zoom_y()
    );
    assert_eq!(
        f.app.view.selected_track(),
        Some(second),
        "the track selected at the save"
    );
    assert_eq!((f.app.view.zoom_x(), f.app.view.zoom_y()), zoom);
    assert!(!f.app.session.is_dirty(), "opening changes nothing");
    let main = f.app.main_window().unwrap();
    for _ in 0..3 {
        f.deliver();
    }
    snapshot_window_into(&mut f, main, "ZONUS_SETTINGS_SNAPSHOT", "-reopened");
    let _ = std::fs::remove_dir_all(dir);
}
