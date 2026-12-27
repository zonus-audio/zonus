//! The Browser's Files tab (C++ `FilesBrowser`): a folder's audio and MIDI files under its folders,
//! the places bar with pinned favourites, the last folder remembered, a selection to drag or import.

use std::path::Path;

use crate::fx_fixture::TempDir;
use zonus_app_core::files_browser::{FilesBrowser, Place};

fn touch(dir: &Path, name: &str) {
    std::fs::write(dir.join(name), b"x").unwrap();
}

fn names(b: &FilesBrowser) -> Vec<String> {
    b.entries()
        .iter()
        .map(|e| {
            if e.is_dir {
                format!("{}/", e.name)
            } else {
                e.name.clone()
            }
        })
        .collect()
}

#[test]
fn a_folder_lists_its_folders_first_then_the_importable_files_a_to_z() {
    let d = TempDir::new("files-list");
    std::fs::create_dir(d.path().join("loops")).unwrap();
    std::fs::create_dir(d.path().join("Drums")).unwrap();
    for n in ["b.wav", "A.aiff", "song.mid", "notes.txt", ".hidden.wav"] {
        touch(d.path(), n);
    }
    let mut b = FilesBrowser::new(d.path(), d.path());
    assert_eq!(b.folder(), d.path());
    assert_eq!(
        names(&b),
        ["Drums/", "loops/", "A.aiff", "b.wav", "song.mid"],
        "folders first, then A-Z ignoring case; a text file and a hidden one are not listed"
    );
    // A double click on a folder enters it; Up comes back.
    assert!(
        b.activate(1).is_empty(),
        "entering a folder imports nothing"
    );
    assert_eq!(b.folder(), d.path().join("loops"));
    assert!(b.can_go_up());
    b.go_up();
    assert_eq!(b.folder(), d.path());
}

#[test]
fn the_selection_drags_or_imports_its_files_never_its_folders() {
    let d = TempDir::new("files-select");
    std::fs::create_dir(d.path().join("sub")).unwrap();
    touch(d.path(), "a.wav");
    touch(d.path(), "b.wav");
    let mut b = FilesBrowser::new(d.path(), d.path());
    b.select(1, false, false);
    b.select(2, true, false);
    assert_eq!(
        b.selected_files(),
        [d.path().join("a.wav"), d.path().join("b.wav")],
        "command-click adds"
    );
    b.select(0, true, false);
    assert_eq!(
        b.selected_files().len(),
        2,
        "a folder is never a file to drag"
    );
    b.select(0, false, false);
    b.select(2, false, true);
    assert_eq!(b.selected_files().len(), 2, "shift-click takes the range");
    assert_eq!(
        b.activate(2),
        [d.path().join("a.wav"), d.path().join("b.wav")],
        "a double click on a file imports the selection"
    );
    b.select(1, false, false);
    assert_eq!(b.audition_path(), Some(d.path().join("a.wav")));
    b.select(0, false, false);
    assert_eq!(b.audition_path(), None, "a folder has nothing to hear");
}

#[test]
fn a_pinned_folder_is_a_place_and_the_last_folder_is_where_it_starts() {
    let home = TempDir::new("files-home");
    let d = TempDir::new("files-places");
    let b = FilesBrowser::new(home.path(), d.path());
    let favourites = b.pin_current(&[]);
    assert_eq!(favourites, [d.path().to_string_lossy().to_string()]);
    assert_eq!(b.pin_current(&favourites), favourites, "pinned once");
    let places = FilesBrowser::places(home.path(), &favourites);
    assert_eq!(places[0], Place::new("Home", home.path(), false));
    let last = places.last().unwrap();
    assert!(
        last.favourite && last.path == d.path(),
        "the favourite last, named by its folder: {last:?}"
    );
    assert_eq!(
        FilesBrowser::unpin(&favourites, &last.path),
        Vec::<String>::new()
    );
    let gone = d.path().join("missing");
    let b = FilesBrowser::new(home.path(), &gone);
    assert_eq!(
        b.folder(),
        home.path(),
        "a remembered folder that is gone: home"
    );
}

#[test]
fn a_folder_entered_waits_for_its_rows_and_a_late_listing_of_another_is_ignored() {
    let root = std::env::temp_dir().join(format!("zonus-fb-async-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    let sub = root.join("Drums");
    std::fs::create_dir_all(&sub).unwrap();
    std::fs::write(sub.join("kick.wav"), b"").unwrap();
    let mut b = zonus_app_core::files_browser::FilesBrowser::new(&root, &root);
    assert!(b.begin_folder(&sub));
    assert!(
        b.loading() && b.entries().is_empty(),
        "nothing shown until read"
    );
    // A listing of the folder it left: ignored.
    b.apply_listing(&root, zonus_app_core::files_browser::read_folder(&root));
    assert!(b.loading());
    b.apply_listing(&sub, zonus_app_core::files_browser::read_folder(&sub));
    assert!(!b.loading());
    let names: Vec<&str> = b.entries().iter().map(|e| e.name.as_str()).collect();
    assert_eq!(names, ["kick.wav"]);
    let _ = std::fs::remove_dir_all(&root);
}
