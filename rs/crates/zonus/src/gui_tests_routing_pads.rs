//! A track's IN and OUT pads driven as a person does: pressed, and a row of their menu clicked --
//! the choice reaches the project by the path the app takes, not by a call into `header_menu`.

use super::*;

/// The open menu's rows: label and centre.
fn menu_rows(f: &mut Fixture) -> Vec<(String, zonus_ui::Point)> {
    let rows = [Role::MenuItem, Role::MenuItemCheckBox, Role::MenuItemRadio];
    f.h.access()
        .nodes()
        .into_iter()
        .filter(|n| rows.contains(&n.role()))
        .filter_map(|n| Some((n.label()?.to_owned(), n.centre())))
        .collect()
}

/// A click in the middle of `track`'s `slot` in the header column.
fn click_slot(f: &mut Fixture, track: zonus_box::Uuid, slot: zonus_app_core::track_slots::Slot) {
    let headers = f.app.views[0].1.arrangement.as_ref().unwrap().headers;
    let o = f.h.ui.rect(headers).unwrap();
    let r = super::headers::slot_rect(f, track, slot);
    f.h.click(zonus_ui::Point::new(
        o.x + (r.x + r.w / 2) as f32,
        o.y + (r.y + r.h / 2) as f32,
    ));
    f.deliver();
}

/// A click on the open menu's row `label` (the first that starts with it).
fn choose(f: &mut Fixture, label: &str) {
    let rows = menu_rows(f);
    let labels: Vec<&String> = rows.iter().map(|(l, _)| l).collect();
    let (_, at) = (rows.iter())
        .find(|(l, _)| l.starts_with(label))
        .unwrap_or_else(|| panic!("no {label:?} in {labels:?}"));
    f.h.click(*at);
    f.deliver();
}

#[test]
fn a_choice_from_the_in_pads_menu_sets_the_tracks_input() {
    use zonus_app_core::track_slots::Slot;
    let Some((dir, copy)) = corpus_copy("audio-plain.zproj", "inpad") else {
        return;
    };
    let mut f = Fixture::new();
    f.with(|a, _| a.open_path(&copy)).unwrap();
    // The person's busses: a mono one, a stereo one, and one on the primary device.
    let bus =
        |name: &str, channels: Vec<i32>, device: &str| zonus_app_core::audio_settings::AudioBus {
            name: name.into(),
            channels,
            device: device.into(),
        };
    f.app.audio_settings.input_busses = vec![
        bus("In 1", vec![0], "External Microphone"),
        bus("Stereo 2", vec![0, 0], "External Microphone"),
        bus("Multi 3", vec![0; 6], ""),
    ];
    let track = super::headers::tall_first_track(&mut f);
    click_slot(&mut f, track, Slot::Input);
    choose(&mut f, "In 1");
    assert_eq!(f.app.session.project.track_input_bus(track), "In 1");
    click_slot(&mut f, track, Slot::Input);
    choose(&mut f, "Default");
    assert_eq!(
        f.app.session.project.track_input_bus(track),
        "",
        "the first channels"
    );
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn a_choice_from_the_out_pads_menu_cuts_the_master_feed() {
    use zonus_app_core::track_slots::Slot;
    let Some((dir, copy)) = corpus_copy("audio-plain.zproj", "outpad-click") else {
        return;
    };
    let mut f = Fixture::new();
    f.with(|a, _| a.open_path(&copy)).unwrap();
    let track = super::headers::tall_first_track(&mut f);
    assert!(
        f.app.session.project.master_send(track),
        "it feeds the master"
    );
    click_slot(&mut f, track, Slot::Output);
    choose(&mut f, "Feed master");
    assert!(!f.app.session.project.master_send(track), "the feed is cut");
    let _ = std::fs::remove_dir_all(dir);
}
