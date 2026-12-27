//! A strip's send positions answering the pointer (C++ `MixerView::sendsMouseDown`,
//! `sendsMouseDrag`, `sendsMouseUp`, `showSendSlotMenu`): an empty position offers a send, the
//! last says where the rest are, ⌘ puts a send at 0 dB, a drag moves its level and commits once, a
//! click opens the list, and its menu sets the tap, mute, phase, or removes it.

use zonus_app_core::menu_rows::MenuRow;
use zonus_app_core::mixer_sends::{self as ms, SlotMenu, SlotPress};
use zonus_app_core::send_level::dragged;
use zonus_box::Uuid;
use zonus_model::project::Project;

fn fx() -> (Project, Uuid, Uuid, Uuid) {
    let mut p = Project::new();
    p.ensure_master_track();
    let vox = p.add_track("Vox", Uuid::nil());
    let verb = p.add_track("Verb", Uuid::nil());
    let delay = p.add_track("Delay", Uuid::nil());
    p.add_send(vox, verb, 0.5, false, 0.0, Default::default());
    (p, vox, verb, delay)
}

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

#[test]
fn an_empty_position_offers_a_send_and_the_last_says_where_the_rest_are() {
    let (mut p, vox, _, delay) = fx();
    let SlotPress::AddMenu(rows) = ms::press(&mut p, vox, 1, 2, false) else {
        panic!("an add menu")
    };
    let offered = items(&rows);
    println!("{offered:?}");
    let to_delay = offered
        .iter()
        .find(|(_, l, ..)| l == "Send to Delay")
        .expect("the delay offered");
    assert!(ms::add(&mut p, vox, to_delay.0), "a send added");
    assert_eq!(p.sends(vox).len(), 2);
    assert_eq!(p.sends(vox)[1].target, delay);
    // Two sends, one position: it stands for both, and a click opens the list.
    assert_eq!(ms::press(&mut p, vox, 0, 1, false), SlotPress::OpenList);
}

#[test]
fn command_puts_a_send_at_0_db_in_one_step() {
    let (mut p, vox, ..) = fx();
    assert_eq!(ms::press(&mut p, vox, 0, 2, true), SlotPress::Edited);
    assert_eq!(p.sends(vox)[0].gain, 1.0);
    p.undo();
    assert_eq!(p.sends(vox)[0].gain, 0.5, "one undo step");
}

#[test]
fn a_drag_moves_the_level_past_its_slack_and_commits_once_and_a_click_opens_the_list() {
    let (mut p, vox, ..) = fx();
    let SlotPress::Drag(mut d) = ms::press(&mut p, vox, 0, 2, false) else {
        panic!("a drag armed")
    };
    d.start_at(100);
    assert_eq!(
        d.drag_to(&p, 98, false),
        None,
        "inside the slack: still a click"
    );
    let live = d.drag_to(&p, 70, false).expect("moving");
    println!("30 px up: {live}");
    assert!((live - dragged(0.5, 30, 150)).abs() < 1e-6);
    let fine = d.drag_to(&p, 70, true).unwrap();
    assert!(
        (fine - dragged(0.5, 30, 600)).abs() < 1e-6,
        "shift: a quarter of the change"
    );
    assert_eq!(p.sends(vox)[0].gain, 0.5, "nothing written while dragging");
    assert_eq!(d.release(&mut p), ms::Release::Committed);
    assert!((p.sends(vox)[0].gain - fine).abs() < 1e-6);
    p.undo();
    assert_eq!(p.sends(vox)[0].gain, 0.5, "one undo step");

    let SlotPress::Drag(mut click) = ms::press(&mut p, vox, 0, 2, false) else {
        panic!()
    };
    click.start_at(100);
    assert_eq!(click.release(&mut p), ms::Release::Click);
}

#[test]
fn a_drag_lets_go_when_the_list_changes_under_it() {
    let (mut p, vox, ..) = fx();
    let SlotPress::Drag(mut d) = ms::press(&mut p, vox, 0, 2, false) else {
        panic!()
    };
    d.start_at(100);
    d.drag_to(&p, 50, false).unwrap();
    p.remove_send(vox, 0);
    assert_eq!(d.drag_to(&p, 40, false), None);
    assert_eq!(d.release(&mut p), ms::Release::Nothing);
}

#[test]
fn the_slot_menu_sets_the_tap_mute_phase_and_removes() {
    let (mut p, vox, verb, _) = fx();
    let rows = ms::slot_menu(&p, vox, 0);
    let header = rows.iter().find_map(|r| match r {
        MenuRow::Header(h) => Some(h.clone()),
        _ => None,
    });
    assert_eq!(header.as_deref(), Some("Vox \u{2192} Verb"));
    let it = items(&rows);
    println!("{it:?}");
    let ticked = |label: &str| it.iter().find(|(_, l, ..)| l == label).unwrap().3;
    assert_eq!(ticked("Post-fader"), Some(true));
    assert_eq!(ticked("Mute send"), Some(false));
    let reset = it.iter().find(|(_, l, ..)| l == "Reset to 0 dB").unwrap();
    assert!(reset.2, "the send is not at 0 dB");

    assert_eq!(
        ms::perform(&mut p, vox, 0, verb, ms::TAP_PRE_FADER),
        SlotMenu::Edited
    );
    assert_eq!(p.sends(vox)[0].tap, 1);
    assert_eq!(
        ms::perform(&mut p, vox, 0, verb, ms::MUTE),
        SlotMenu::Edited
    );
    assert!(p.sends(vox)[0].mute);
    assert_eq!(
        ms::perform(&mut p, vox, 0, verb, ms::PHASE),
        SlotMenu::Edited
    );
    assert!(p.sends(vox)[0].phase);
    assert_eq!(
        ms::perform(&mut p, vox, 0, verb, ms::RESET),
        SlotMenu::Edited
    );
    assert_eq!(p.sends(vox)[0].gain, 1.0);
    assert_eq!(
        ms::perform(&mut p, vox, 0, verb, ms::DETAILS),
        SlotMenu::OpenList
    );
    // A menu answered after the list moved does not edit another send.
    assert_eq!(
        ms::perform(&mut p, vox, 0, Uuid::new_v4(), ms::REMOVE),
        SlotMenu::Nothing
    );
    assert_eq!(
        ms::perform(&mut p, vox, 0, verb, ms::REMOVE),
        SlotMenu::Edited
    );
    assert!(p.sends(vox).is_empty());
}

#[test]
fn the_masters_out_pad_picks_the_bus_the_mix_leaves_on() {
    use zonus_app_core::mixer_menu::{self as mm};
    let busses = vec!["Main".to_string(), "Phones".to_string()];
    let rows = mm::master_out_menu("Phones", &busses);
    let it = items(&rows);
    println!("{it:?}");
    assert_eq!(it[0].1, "Default (first channels)");
    assert_eq!(it[0].3, Some(false));
    assert_eq!(
        it[2],
        (mm::MASTER_OUT + 2, "Phones".into(), true, Some(true))
    );
    assert_eq!(
        mm::master_out_choice(mm::MASTER_OUT + 1, &busses),
        Some("Main".into())
    );
    assert_eq!(
        mm::master_out_choice(mm::MASTER_OUT, &busses),
        Some(String::new()),
        "the default"
    );
    assert_eq!(mm::master_out_choice(mm::MASTER_OUT + 9, &busses), None);
    let none = items(&mm::master_out_menu("", &[]));
    assert_eq!(
        none[1],
        (0, "No output busses configured".into(), false, None)
    );
}
