//! Which track feeds a device's sidechain inputs, and from where in it (C++ `SidechainPicker.h`
//! and `DeviceEditor`'s sidechain row): every track but the device's own, one source and tap per
//! input, one undo step per choice.

use zonus_app_core::menu_rows::MenuRow;
use zonus_app_core::sidechain_picks::{self as sc, SidechainInput};
use zonus_box::Uuid;

use crate::fx_fixture::project;

fn items(rows: &[MenuRow]) -> Vec<(u32, String, bool, Option<bool>)> {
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
            MenuRow::Submenu { rows, .. } => out.extend(items(rows)),
            _ => {}
        }
    }
    out
}

fn id_of(rows: &[MenuRow], label: &str) -> u32 {
    items(rows)
        .into_iter()
        .find(|(_, l, ..)| l == label)
        .map(|(id, ..)| id)
        .unwrap_or_else(|| panic!("no {label:?}"))
}

#[test]
fn one_input_offers_none_and_every_other_track_and_the_taps_in_signal_order() {
    let mut p = project();
    let vox = p.add_track("Vox", Uuid::nil());
    let kick = p.add_track("Kick", Uuid::nil());
    let device = p.add_effect(vox, "compressor");
    let inputs = [SidechainInput::default()];
    let rows = sc::menu(&p, vox, device, &inputs);
    let it = items(&rows);
    println!("{it:?}");
    let labels: Vec<&str> = it.iter().map(|(_, l, ..)| l.as_str()).collect();
    assert!(labels.contains(&"Kick"));
    assert!(!labels.contains(&"Vox"), "not the device's own track");
    assert_eq!(it[0].1, "None");
    assert_eq!(it[0].3, Some(true), "nothing wired yet");
    let taps: Vec<(&str, Option<bool>)> = it
        .iter()
        .filter(|(_, l, ..)| l.starts_with("pre") || l == "post")
        .map(|(_, l, _, c)| (l.as_str(), *c))
        .collect();
    assert_eq!(
        taps,
        [
            ("pre-FX", Some(false)),
            ("pre-fader", Some(true)),
            ("post", Some(false))
        ],
        "pre-fader is the default"
    );

    sc::perform(&mut p, vox, device, &inputs, id_of(&rows, "Kick"));
    assert_eq!(p.device_sidechain_source(device, 0), kick);
    assert_eq!(p.device_sidechain_tap(device, 0), 1, "the tap kept");
    let rows = sc::menu(&p, vox, device, &inputs);
    sc::perform(&mut p, vox, device, &inputs, id_of(&rows, "post"));
    assert_eq!(
        (
            p.device_sidechain_source(device, 0),
            p.device_sidechain_tap(device, 0)
        ),
        (kick, 0)
    );
    p.undo();
    assert_eq!(
        p.device_sidechain_tap(device, 0),
        1,
        "one undo step a choice"
    );
    let rows = sc::menu(&p, vox, device, &inputs);
    sc::perform(&mut p, vox, device, &inputs, id_of(&rows, "None"));
    assert!(p.device_sidechain_source(device, 0).is_nil());
}

#[test]
fn several_inputs_each_get_a_submenu_saying_what_feeds_it() {
    let mut p = project();
    let vox = p.add_track("Vox", Uuid::nil());
    let kick = p.add_track("Kick", Uuid::nil());
    let device = p.add_effect(vox, "eq");
    let inputs = [
        SidechainInput {
            name: "Band 1".into(),
            in_use: false,
        },
        SidechainInput {
            name: "Band 2".into(),
            in_use: true,
        },
        SidechainInput {
            name: String::new(),
            in_use: false,
        },
    ];
    p.set_device_sidechain_source(device, 0, kick, 1);
    let rows = sc::menu(&p, vox, device, &inputs);
    let titles: Vec<String> = rows
        .iter()
        .filter_map(|r| match r {
            MenuRow::Submenu { title, .. } => Some(title.clone()),
            _ => None,
        })
        .collect();
    println!("{titles:?}");
    assert_eq!(
        titles,
        ["Band 1 (Kick)", "Band 2 (!)", "Sidechain 3"],
        "what feeds it; on with nothing wired; a plain number"
    );
    // The third input's Kick is its own item.
    let third = match &rows
        .iter()
        .filter(|r| matches!(r, MenuRow::Submenu { .. }))
        .nth(2)
    {
        Some(MenuRow::Submenu { rows, .. }) => rows.clone(),
        _ => unreachable!(),
    };
    sc::perform(&mut p, vox, device, &inputs, id_of(&third, "Kick"));
    assert_eq!(p.device_sidechain_source(device, 2), kick);
    assert!(sc::is_sidechain_item(id_of(&third, "Kick")));
    assert!(!sc::has_sidechain(&[]) && sc::has_sidechain(&inputs));
}
