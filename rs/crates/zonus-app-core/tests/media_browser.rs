//! The Browser's Project Media tab (C++ `MediaBrowser`): the pool's rows, their badge, a row's menu
//! and what it does, the selection kept across a refresh.

use crate::fx_fixture::project;
use zonus_app_core::media_browser::{MediaBrowser, MediaChoice};
use zonus_app_core::menu_rows::MenuRow;
use zonus_box::Uuid;
use zonus_model::project::{ClipInput, Project};

fn clip(p: &mut Project, track: Uuid, media: &str, path: &str) -> Uuid {
    let c = p.add_clip(
        track,
        &ClipInput {
            name: media.into(),
            length: 1000,
            source_rate: 48000.0,
            media: media.into(),
            ..ClipInput::default()
        },
        path,
    );
    p.note_media_length(media, Some(1000));
    c
}

fn enabled(rows: &[MenuRow]) -> Vec<(String, bool)> {
    rows.iter()
        .filter_map(|r| match r {
            MenuRow::Item { label, enabled, .. } => Some((label.clone(), *enabled)),
            _ => None,
        })
        .collect()
}

#[test]
fn a_used_source_selects_its_clips_and_an_unused_one_can_go() {
    let mut p = project();
    let t = p.add_track("Drums", Uuid::nil());
    let kick = clip(&mut p, t, "kick.wav", "/nowhere/kick.wav");
    let mut b = MediaBrowser::default();
    b.refresh(&p);
    assert_eq!(b.empty_hint(), None);
    assert_eq!(b.rows().len(), 1);
    assert_eq!(MediaBrowser::badge(&b.rows()[0]), "1\u{d7}");
    assert_eq!(
        enabled(&b.row_menu(0)),
        [
            ("Reveal in Finder".to_string(), false),
            ("Select clips using this".to_string(), true),
            ("Remove if unused".to_string(), false),
        ],
        "a file that is gone cannot be revealed; a used source cannot be removed"
    );
    let select = match &b.row_menu(0)[1] {
        MenuRow::Item { id, .. } => *id,
        _ => unreachable!(),
    };
    assert_eq!(
        b.row_choice(&p, 0, select),
        Some(MediaChoice::SelectClips(vec![kick]))
    );
    b.select(0);
    assert_eq!(
        b.activate(0).as_deref(),
        Some(std::path::Path::new("/nowhere/kick.wav")),
        "a double click imports the source again"
    );
    assert_eq!(b.drag_path(), None, "a file that is gone is not dragged");
    assert!(!b.remove(&mut p, 0), "used: kept");

    p.remove_clips(&[kick], 0);
    b.refresh(&p);
    assert_eq!(MediaBrowser::badge(&b.rows()[0]), "0\u{d7}");
    assert_eq!(b.selected(), Some(0), "the selection kept across a refresh");
    assert!(b.remove(&mut p, 0), "unused: removed");
    assert_eq!(b.empty_hint(), Some("No media in this project yet."));
}
