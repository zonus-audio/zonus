//! The mixer's insert positions (C++ `MixerView::insertsMouseDown`, `showInsertMenu`, and
//! `model::deviceWindowChoices`): a device opens its window, an empty position opens the plug-in
//! browser, and `+N more` opens the FX panel. The menu bypasses, removes and picks device channels.

use zonus_app_core::insert_column::{
    self as ic, InsertChoice, InsertPress, window_choices, window_label,
};
use zonus_app_core::menu_rows::MenuRow;
use zonus_app_core::mixer_columns::InsertCell;
use zonus_box::Uuid;
use zonus_model::project::ALL_CHANNELS;

use crate::fx_fixture::project;

fn labels(rows: &[MenuRow]) -> Vec<(u32, String, bool, Option<bool>)> {
    let mut out = Vec::new();
    for r in rows {
        match r {
            MenuRow::Item {
                id,
                label,
                enabled,
                checked,
                ..
            } => out.push((*id, label.clone(), *enabled, *checked)),
            MenuRow::Submenu { title, rows } => {
                out.push((0, title.clone(), true, None));
                out.extend(labels(rows));
            }
            _ => {}
        }
    }
    out
}

#[test]
fn each_position_opens_the_corresponding_window() {
    let d = Uuid::new_v4();
    let device = InsertCell::Device {
        label: "Comp".into(),
        depth: 0,
        role: zonus_app_core::mixer_columns::InsertRole::Audio,
        starved: false,
        device: d,
        missing: false,
    };
    assert_eq!(ic::press(&device), InsertPress::OpenDevice(d));
    assert_eq!(ic::press(&InsertCell::Empty), InsertPress::AddPlugin);
    assert_eq!(ic::press(&InsertCell::More(3)), InsertPress::OpenFx);
}

#[test]
fn a_tracks_windows_are_all_then_its_pairs_then_those_between() {
    let six: Vec<String> = window_choices(6)
        .iter()
        .map(|w| window_label(*w, 6))
        .collect();
    assert_eq!(six, ["All (1-6)", "1/2", "3/4", "5/6", "2/3", "4/5"]);
    assert!(
        window_choices(2).is_empty(),
        "a pair has one window: no picker"
    );
    assert_eq!(
        window_choices(5).len(),
        1 + 2 + 2,
        "an odd track's last channel via 4/5"
    );
}

#[test]
fn the_menu_bypasses_removes_and_picks_the_channels_one_step_each() {
    let mut p = project();
    let t = p.add_track("Six", Uuid::nil());
    p.set_track_channels(t, 6);
    let d = p.add_effect(t, "compressor");
    let rows = ic::menu(&p, t, d, "Compressor", false, true);
    let it = labels(&rows);
    println!("{it:?}");
    let graph = it.iter().find(|(id, ..)| *id == ic::MINI_GRAPH).unwrap();
    assert!(!graph.2, "no picture to draw: greyed, not hidden");
    assert!(
        it.iter().any(|(_, l, ..)| l == "Channels 1/2"),
        "running on 1/2"
    );

    assert_eq!(ic::perform(&mut p, t, d, ic::BYPASS), InsertChoice::Edited);
    assert!(
        labels(&ic::menu(&p, t, d, "C", false, true))
            .iter()
            .any(|(id, _, _, c)| *id == ic::BYPASS && *c == Some(true))
    );
    p.undo();
    assert!(
        labels(&ic::menu(&p, t, d, "C", false, true))
            .iter()
            .any(|(id, _, _, c)| *id == ic::BYPASS && *c == Some(false)),
        "one undo step"
    );

    ic::perform(&mut p, t, d, ic::WINDOW + 2);
    assert_eq!(
        (p.effect_channel_offset(d), p.effect_channel_count(d)),
        (2, 0),
        "3/4"
    );
    ic::perform(&mut p, t, d, ic::WHOLE_TRACK);
    assert_eq!(p.effect_channel_count(d), ALL_CHANNELS);
    assert_eq!(ic::perform(&mut p, t, d, ic::OPEN), InsertChoice::Open);
    ic::perform(&mut p, t, d, ic::REMOVE);
    assert!(p.effect_ids(t).is_empty(), "removed");
}
