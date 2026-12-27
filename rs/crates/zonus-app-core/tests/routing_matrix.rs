//! The routing matrix's rows and what each cell holds (C++ `model/RoutingMatrix`, the matrix cases
//! of `Tests_RoutingMatrix`): a row per track, a row per channel group under an unfolded wide one,
//! and each send on the row its channels lie in.

use zonus_app_core::channel_picks::SourcePick;
use zonus_app_core::routing_matrix::{self as mx, Row};
use zonus_box::Uuid;
use zonus_model::project::{Project, SendChannels};

fn labels(p: &Project, t: Uuid) -> String {
    mx::channel_groups_of(p, t)
        .iter()
        .map(|g| g.label.clone())
        .collect::<Vec<_>>()
        .join(", ")
}

#[test]
fn a_wide_tracks_rows_are_its_pairs_and_an_odd_last_channel_and_a_stereo_track_has_none() {
    let mut p = Project::new();
    p.ensure_master_track();
    let six = p.add_track("Six", Uuid::nil());
    let five = p.add_track("Five", Uuid::nil());
    let bus = p.add_track("Bus", Uuid::nil());
    p.set_track_channels(six, 6);
    p.set_track_channels(five, 5);
    assert_eq!(labels(&p, six), "1/2, 3/4, 5/6");
    assert_eq!(labels(&p, five), "1/2, 3/4, 5 mono");
    assert_eq!(labels(&p, bus), "");

    let rows = mx::rows_of(&p, &[six]);
    let shape: Vec<String> = rows
        .iter()
        .map(|r| match r.group {
            None => {
                let mark = match (r.expandable, r.expanded) {
                    (true, true) => "-",
                    (true, false) => "+",
                    _ => "",
                };
                format!("{}{mark}", p.track_name(r.track))
            }
            Some(_) => format!(">{}", r.channels.label),
        })
        .collect();
    println!("{shape:?}");
    assert_eq!(
        shape.join(" "),
        "Six- >1/2 >3/4 >5/6 Five+ Bus",
        "unfolded Six; the master is no row"
    );
}

#[test]
fn folded_a_tracks_cell_holds_all_its_sends_unfolded_each_goes_to_the_row_it_lies_in() {
    let mut p = Project::new();
    p.ensure_master_track();
    let six = p.add_track("Six", Uuid::nil());
    let bus = p.add_track("Bus", Uuid::nil());
    p.set_track_channels(six, 6);
    let ch = |first, count| SendChannels {
        src_first: first,
        src_count: count,
        dst_first: 0,
    };
    p.add_send(six, bus, 1.0, false, 0.0, ch(0, 0)); // all of it
    p.add_send(six, bus, 1.0, false, 0.0, ch(2, 2)); // 3/4
    p.add_send(six, bus, 1.0, false, 0.0, ch(4, 1)); // 5 alone
    let groups = mx::channel_groups_of(&p, six);
    let cell = |row: &Row| format!("{:?}", mx::sends_in_cell(&p, six, bus, row, &groups));
    let folded = Row {
        track: six,
        expandable: true,
        ..Row::default()
    };
    let unfolded = Row {
        expanded: true,
        ..folded.clone()
    };
    let group = |g: usize| Row {
        track: six,
        group: Some(g),
        channels: groups[g].clone(),
        ..Row::default()
    };
    let got = format!(
        "{}{}{}{}{}",
        cell(&folded),
        cell(&unfolded),
        cell(&group(0)),
        cell(&group(1)),
        cell(&group(2))
    );
    assert_eq!(got, "[0, 1, 2][0][][1][2]");
}

#[test]
fn a_pick_is_in_a_group_when_every_channel_it_takes_lies_there() {
    let g = mx::Group {
        label: "3/4".into(),
        first: 2,
        count: 2,
    };
    assert!(mx::in_group(SourcePick { first: 2, count: 2 }, 6, &g));
    assert!(mx::in_group(SourcePick { first: 3, count: 1 }, 6, &g));
    assert!(
        !mx::in_group(SourcePick { first: 2, count: 4 }, 6, &g),
        "spans groups"
    );
    assert!(
        !mx::in_group(SourcePick { first: 0, count: 0 }, 6, &g),
        "the whole track"
    );
    assert!(mx::in_group(
        SourcePick { first: 4, count: 0 },
        6,
        &mx::Group {
            label: "5/6".into(),
            first: 4,
            count: 2
        }
    ));
}

#[test]
fn hardware_sends_go_to_their_bus_and_their_group() {
    let mut p = Project::new();
    p.ensure_master_track();
    let six = p.add_track("Six", Uuid::nil());
    p.set_track_channels(six, 6);
    let ch = |first, count| SendChannels {
        src_first: first,
        src_count: count,
        dst_first: 0,
    };
    p.add_hw_send(six, "Phones", 1.0, true, 0.0, ch(2, 2));
    p.add_hw_send(six, "Talkback", 1.0, true, 0.0, ch(4, 2));
    let groups = mx::channel_groups_of(&p, six);
    let pair = Row {
        track: six,
        group: Some(1),
        channels: groups[1].clone(),
        ..Row::default()
    };
    assert_eq!(mx::hw_sends_in_cell(&p, six, "Phones", &pair, &groups), [0]);
    assert!(mx::hw_sends_in_cell(&p, six, "Talkback", &pair, &groups).is_empty());
}
