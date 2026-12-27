//! The view state kept in the project (C++ `persistViewStateIntoProject` before a save, and its
//! counterpart in `adoptCurrentProjectGraph` on open): the selected track, the zoom, mono
//! waveforms and the machine's bus set -- view properties, so a save neither adds to the history
//! nor leaves the project unsaved.

use zonus_app_core::audio_settings::{AudioBus, AudioSettings};
use zonus_app_core::session::{ProjectKind, Session};
use zonus_app_core::view_persist::{persist_view_state, restore_view_state};
use zonus_app_core::view_state::ViewState;

const SR: f64 = 48000.0;

fn scratch(name: &str) -> std::path::PathBuf {
    let d = std::env::temp_dir().join(format!("zonus-viewpersist-{}-{}", std::process::id(), name));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

#[test]
fn the_view_state_is_saved_with_the_project_and_restored_on_open() {
    let dir = scratch("roundtrip");
    let mut s = Session::untitled(SR, 24);
    let drums = s.project.add_track("Drums", Default::default());
    let _bass = s.project.add_track("Bass", Default::default());
    let mut view = ViewState::default();
    view.select_track(Some(drums));
    view.set_zoom_x(2.5);
    view.set_zoom_y(0.75);
    view.set_waveform_mono(true);
    let audio = AudioSettings {
        input_busses: vec![AudioBus {
            name: "Guitar".into(),
            channels: vec![0],
            ..Default::default()
        }],
        ..Default::default()
    };

    let history = s.project.graph().history_mark();
    persist_view_state(&mut s.project, &view, &audio);
    assert_eq!(
        s.project.graph().history_mark(),
        history,
        "nothing undoable"
    );
    let path = dir.join("Song.zproj");
    s.save(&path, ProjectKind::Folder, SR).unwrap();
    assert!(!s.is_dirty(), "the save's own view writes leave it saved");

    let opened = Session::open(&path).unwrap();
    let mut back = ViewState::default();
    back.select_track(Some(uuid_of_nothing()));
    restore_view_state(&opened.project, &mut back);
    println!(
        "selected {:?} zoom {} x {} mono {}",
        back.selected_track(),
        back.zoom_x(),
        back.zoom_y(),
        back.is_waveform_mono()
    );
    assert_eq!(back.selected_track(), Some(drums));
    assert_eq!((back.zoom_x(), back.zoom_y()), (2.5, 0.75));
    assert!(back.is_waveform_mono());
    let busses: Vec<String> = opened
        .project
        .input_bus_layout()
        .into_iter()
        .map(|b| b.name)
        .collect();
    assert_eq!(busses, ["Guitar"], "the bus set travels with the project");
    let _ = std::fs::remove_dir_all(dir);
}

fn uuid_of_nothing() -> zonus_box::Uuid {
    zonus_box::Uuid::from_u128(0x1234)
}

#[test]
fn a_saved_selection_whose_track_is_gone_selects_nothing_and_an_old_project_keeps_the_defaults() {
    let mut s = Session::untitled(SR, 24);
    let gone = s.project.add_track("Gone", Default::default());
    let mut view = ViewState::default();
    view.select_track(Some(gone));
    persist_view_state(&mut s.project, &view, &AudioSettings::default());
    s.project.remove_track(gone);
    let mut back = ViewState::default();
    back.select_track(Some(uuid_of_nothing()));
    back.set_zoom_x(3.0);
    restore_view_state(&s.project, &mut back);
    assert_eq!(
        back.selected_track(),
        None,
        "the old project's selection dropped, none found"
    );

    let fresh = Session::untitled(SR, 24);
    let mut back = ViewState::default();
    back.set_zoom_x(3.0);
    restore_view_state(&fresh.project, &mut back);
    assert_eq!(
        (back.zoom_x(), back.zoom_y()),
        (1.0, 1.0),
        "unset: C++'s 1.0"
    );
}
