//! File > Open Recent's list: how a project is named, the ids its items carry, and how it is kept
//! in `ui.json` -- only the list changed, whatever else is in the file left as it is there.

use zonus_app_core::recent_projects::{self as rp, RecentChoice};
use zonus_app_core::ui_settings::{UI_FILE, UiSettings};

fn temp(tag: &str) -> std::path::PathBuf {
    let d = std::env::temp_dir().join(format!("zonus-recent-{}-{tag}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

#[test]
fn a_project_is_named_with_its_folder_and_marked_when_missing() {
    let d = temp("label");
    let song = d.join("Song.zproj");
    std::fs::create_dir_all(&song).unwrap();
    let folder = d.file_name().unwrap().to_string_lossy().into_owned();
    assert_eq!(
        rp::label(&song.to_string_lossy()),
        format!("Song.zproj   \u{2014}  {folder}")
    );
    let gone = d.join("Gone.zproj");
    assert_eq!(
        rp::label(&gone.to_string_lossy()),
        format!("Gone.zproj   \u{2014}  {folder}  (missing)")
    );
    assert_eq!(
        rp::choice_of(rp::RECENT_BASE + 3),
        Some(RecentChoice::Open(3))
    );
    assert_eq!(rp::choice_of(rp::RECENT_CLEAR), Some(RecentChoice::Clear));
    assert_eq!(
        rp::choice_of(rp::RECENT_BASE + 12),
        None,
        "past the list's maximum"
    );
    assert_eq!(rp::choice_of(0x2000), None);
    let _ = std::fs::remove_dir_all(d);
}

#[test]
fn the_list_is_written_alone_and_an_unreadable_file_is_left_alone() {
    let d = temp("store");
    // What another program wrote: a setting this app knows, one it does not.
    std::fs::write(
        d.join(UI_FILE),
        r#"{"theme": "light", "fromCpp": 7, "recentProjects": ["/old"]}"#,
    )
    .unwrap();
    // This app's copy is older: dark, and the list as it read it.
    let mut st = UiSettings {
        recent_projects: vec!["/old".into()],
        ..Default::default()
    };
    rp::remember(&mut st, Some(&d), "/new").unwrap();
    assert_eq!(st.recent_projects, ["/new", "/old"]);
    let (on_disk, ok) = UiSettings::load(&d);
    assert!(ok);
    assert_eq!(on_disk.recent_projects, ["/new", "/old"]);
    assert_eq!(on_disk.theme, "light", "the file's own setting kept");
    let text = std::fs::read_to_string(d.join(UI_FILE)).unwrap();
    assert!(
        text.contains("\"fromCpp\": 7"),
        "an unknown key kept: {text}"
    );

    rp::remember(&mut st, Some(&d), "/old").unwrap();
    assert_eq!(
        st.recent_projects,
        ["/old", "/new"],
        "moved to the front, once"
    );
    rp::forget(&mut st, Some(&d), "/new").unwrap();
    assert_eq!(UiSettings::load(&d).0.recent_projects, ["/old"]);
    rp::clear(&mut st, Some(&d)).unwrap();
    assert!(UiSettings::load(&d).0.recent_projects.is_empty());

    // No settings folder (a test, the defaults): the list changes, nothing is written.
    rp::remember(&mut st, None, "/x").unwrap();
    assert_eq!(st.recent_projects, ["/x"]);

    std::fs::write(d.join(UI_FILE), "{ not json").unwrap();
    assert!(rp::remember(&mut st, Some(&d), "/y").is_err());
    assert_eq!(
        std::fs::read_to_string(d.join(UI_FILE)).unwrap(),
        "{ not json",
        "never the defaults over a file it cannot read"
    );
    let _ = std::fs::remove_dir_all(d);
}
