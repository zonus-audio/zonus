//! The routing pads' state and the IN, OUT and VCA menus (C++ `TrackIo.cpp`): what lights each
//! half, what each menu ticks, and what a choice writes.

use zonus_app_core::audio_settings::AudioBus;
use zonus_app_core::menu_rows::MenuRow;
use zonus_app_core::routing_menus as rm;
use zonus_app_core::routing_pads::RoutingPads;
use zonus_box::Uuid;
use zonus_model::project::Project;
use zonus_model::track_io::NONE_SENTINEL;

fn bus(name: &str, channels: Vec<i32>) -> AudioBus {
    AudioBus {
        name: name.into(),
        channels,
        device: String::new(),
    }
}

/// The checked state of the item `id`, or None when there is no such ticking item.
fn tick(rows: &[MenuRow], id: u32) -> Option<bool> {
    rows.iter().find_map(|r| match r {
        MenuRow::Item { id: i, checked, .. } if *i == id => *checked,
        MenuRow::Submenu { rows, .. } => tick(rows, id),
        _ => None,
    })
}

fn label(rows: &[MenuRow], id: u32) -> Option<(String, bool)> {
    rows.iter().find_map(|r| match r {
        MenuRow::Item {
            id: i,
            label,
            enabled,
            ..
        } if *i == id => Some((label.clone(), *enabled)),
        _ => None,
    })
}

#[test]
fn a_new_track_feeds_the_master_and_listens_to_nothing() {
    let mut p = Project::new();
    let t = p.add_track("A", Uuid::nil());
    let pads = RoutingPads::of(&p, t);
    assert_eq!(
        pads,
        RoutingPads {
            parent_bus: true,
            ..Default::default()
        },
        "a new track's inputs are explicitly none (C++ `addTrack` too): {pads:?}"
    );
}

#[test]
fn the_input_menu_ticks_the_state_and_writes_the_choice() {
    let mut p = Project::new();
    let t = p.add_track("A", Uuid::nil());
    let busses = [bus("Guitar", vec![0]), bus("Mics", (0..8).collect())];
    let sources = ["Keys".to_string()];
    let rows = rm::input_menu(&p, t, &busses, &sources);
    assert_eq!(tick(&rows, rm::AUDIO_NONE), Some(true));
    assert_eq!(tick(&rows, rm::AUDIO_DEFAULT), Some(false));
    assert_eq!(tick(&rows, rm::MIDI_NONE), Some(true));
    assert_eq!(
        label(&rows, rm::IN_BUS + 1).map(|l| l.0),
        Some("Mics (8 ch)".into()),
        "a wide bus says how wide"
    );

    assert!(rm::perform(
        &mut p,
        t,
        rm::IN_BUS + 1,
        &busses,
        &sources,
        &[],
        &[]
    ));
    assert_eq!(p.track_input_bus(t), "Mics");
    assert!(rm::perform(
        &mut p,
        t,
        rm::MIDI_NONE,
        &busses,
        &sources,
        &[],
        &[]
    ));
    assert_eq!(p.track_midi_source(t), NONE_SENTINEL);
    let pads = RoutingPads::of(&p, t);
    assert!(
        pads.audio_in && !pads.midi_in,
        "MIDI explicitly none: {pads:?}"
    );
    assert!(rm::perform(
        &mut p,
        t,
        rm::AUDIO_DEFAULT,
        &busses,
        &sources,
        &[],
        &[]
    ));
    assert!(rm::perform(
        &mut p,
        t,
        rm::MIDI_ANY,
        &busses,
        &sources,
        &[],
        &[]
    ));
    let rows = rm::input_menu(&p, t, &busses, &sources);
    assert_eq!(tick(&rows, rm::AUDIO_DEFAULT), Some(true));
    assert_eq!(tick(&rows, rm::MIDI_ANY), Some(true));
    let pads = RoutingPads::of(&p, t);
    assert!(pads.audio_in && pads.midi_in, "{pads:?}");
    assert!(rm::perform(
        &mut p,
        t,
        rm::MIDI_SOURCE,
        &busses,
        &sources,
        &[],
        &[]
    ));
    assert_eq!(p.track_midi_source(t), "Keys");
}

#[test]
fn the_output_menu_ticks_busses_selects_a_port_and_flips_the_feed() {
    let mut p = Project::new();
    let folder = p.add_track("F", Uuid::nil());
    let t = p.add_track("A", folder);
    let outs = ["Phones".to_string(), "Monitors".to_string()];
    let ports = ["Synth".to_string()];
    let rows = rm::output_menu(&p, t, &outs, &ports);
    assert_eq!(
        label(&rows, rm::FEED_PARENT).map(|l| l.0),
        Some("Feed parent folder".into()),
        "in a folder it feeds the folder"
    );
    assert_eq!(tick(&rows, rm::FEED_PARENT), Some(true));
    assert_eq!(tick(&rows, rm::MIDI_OUT_NONE), Some(true));
    assert_eq!(
        tick(&rows, rm::MIDI_CHANNEL),
        None,
        "no channel without a port"
    );

    let go = |p: &mut Project, id| rm::perform(p, t, id, &[], &[], &outs, &ports);
    go(&mut p, rm::OUT_BUS + 1);
    go(&mut p, rm::OUT_BUS);
    assert_eq!(p.hw_send_buses(t), vec!["Monitors", "Phones"]);
    go(&mut p, rm::OUT_BUS + 1);
    assert_eq!(
        p.hw_send_buses(t),
        vec!["Phones"],
        "a ticked bus is removed"
    );
    go(&mut p, rm::FEED_PARENT);
    assert!(!p.master_send(t));
    go(&mut p, rm::MIDI_PORT);
    go(&mut p, rm::MIDI_CHANNEL + 10);
    let pads = RoutingPads::of(&p, t);
    assert!(
        !pads.parent_bus && pads.hw_sends && pads.midi_out,
        "{pads:?}"
    );
    let rows = rm::output_menu(&p, t, &outs, &ports);
    assert_eq!(tick(&rows, rm::OUT_BUS), Some(true));
    assert_eq!(tick(&rows, rm::MIDI_PORT), Some(true));
    assert_eq!(tick(&rows, rm::MIDI_CHANNEL + 10), Some(true));

    let empty = rm::output_menu(&p, t, &[], &[]);
    assert_eq!(
        label(&empty, 0).map(|l| l.1),
        Some(false),
        "an empty list says so, greyed"
    );
}

#[test]
fn the_vca_menu_joins_leaves_greys_a_loop_with_its_reason_and_makes_a_group() {
    let mut p = Project::new();
    let t = p.add_track("A", Uuid::nil());
    let v1 = p.add_vca_track("Drums");
    let v2 = p.add_vca_track("All");
    assert_eq!(rm::vca_groups(&p), vec![v1, v2]);

    rm::perform(&mut p, t, rm::VCA_GROUP, &[], &[], &[], &[]);
    assert_eq!(p.vca_masters_of(t), vec![v1]);
    assert!(RoutingPads::of(&p, t).vca);
    // v1 under v2; then v2 cannot join v1: it would be a loop, and the menu says why.
    p.assign_to_vca(v1, v2);
    let rows = rm::vca_menu(&p, v2);
    let (text, enabled) = label(&rows, rm::VCA_GROUP).unwrap();
    assert!(!enabled && text.contains("loop"), "{text}");

    let rows = rm::vca_menu(&p, t);
    assert_eq!(tick(&rows, rm::VCA_GROUP), Some(true));
    rm::perform(&mut p, t, rm::VCA_GROUP, &[], &[], &[], &[]);
    assert!(p.vca_masters_of(t).is_empty(), "a ticked group is left");

    let before = p.graph().history_mark();
    rm::perform(&mut p, t, rm::NEW_VCA, &[], &[], &[], &[]);
    assert_eq!(rm::vca_groups(&p).len(), 3);
    assert_eq!(
        p.vca_masters_of(t).len(),
        1,
        "the track is in the new group"
    );
    p.undo();
    assert_eq!(
        p.graph().history_mark().depth,
        before.depth,
        "one undo step"
    );
    assert_eq!(rm::vca_groups(&p).len(), 2);
    rm::perform(&mut p, t, rm::LEAVE_ALL_VCAS, &[], &[], &[], &[]);
    assert!(p.vca_masters_of(t).is_empty());
}

#[test]
fn sends_and_receives_light_their_halves() {
    let mut p = Project::new();
    let a = p.add_track("A", Uuid::nil());
    let b = p.add_track("B", Uuid::nil());
    zonus_model::sendroute::add_if_allowed(&mut p, a, b, false);
    let (pa, pb) = (RoutingPads::of(&p, a), RoutingPads::of(&p, b));
    assert!(pa.sends && !pa.receives, "{pa:?}");
    assert!(!pb.sends && pb.receives, "{pb:?}");
}

/// Every item in `rows` and its submenus: (id, label, enabled, checked).
fn all_items(rows: &[MenuRow]) -> Vec<(u32, String, bool, Option<bool>)> {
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
                out.extend(all_items(rows));
            }
            _ => {}
        }
    }
    out
}

#[test]
fn out_offers_the_parent_feeds_channels_when_a_side_is_wider_than_two() {
    let mut p = Project::new();
    p.ensure_master_track();
    let six = p.add_track("Six", Uuid::nil());
    let two = p.add_track("Two", Uuid::nil());
    p.set_track_channels(six, 6);
    let none = all_items(&rm::output_menu(&p, two, &[], &[]));
    assert!(
        !none.iter().any(|(_, l, ..)| l.starts_with("Channels")),
        "stereo into stereo: one answer, no question"
    );
    let it = all_items(&rm::output_menu(&p, six, &[], &[]));
    println!("{it:?}");
    assert!(it.iter().any(|(_, l, ..)| l == "Channels 1/2\u{2192}1/2"));
    let range = it.iter().find(|(_, l, ..)| l.starts_with("Range")).unwrap();
    assert!(range.2, "a range is typed into a prompt");
    assert!(rm::wants_parent_range(&p, six, range.0));
    assert!(
        !rm::typed_parent_range(&mut p, six, "9"),
        "no channel 9: refused"
    );
    assert!(rm::typed_parent_range(&mut p, six, "5-6"));
    assert_eq!(p.track_parent_mapping(six).src_first, 4);
    p.undo();
    let id = it
        .iter()
        .find(|(_, l, ..)| l == "3/4")
        .map(|(id, ..)| *id)
        .unwrap();
    assert!(rm::perform(&mut p, six, id, &[], &[], &[], &[]));
    let m = p.track_parent_mapping(six);
    assert_eq!((m.src_first, m.count), (2, 2), "3/4 feeds the master");
    p.undo();
    assert_eq!(p.track_parent_mapping(six).count, 0, "one undo step");
}
