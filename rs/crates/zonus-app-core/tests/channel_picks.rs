//! Which channels a route takes and where they land, as a person picks them (C++
//! `model/ChannelChoices.h`'s menus, `app/ChannelRouteMenu`; the cases of `Tests_RoutingMatrix`).

use zonus_app_core::channel_picks::{
    SourcePick, channel_range_from_text, destination_starts, route_label, send_reach,
    source_choices, source_pick_label,
};
use zonus_app_core::menu_rows::MenuRow;
use zonus_app_core::route_menu::{self as rmenu, Route, RouteChoice};

#[test]
fn a_typed_range_reads_as_first_and_count_and_anything_else_is_refused() {
    let read: Vec<String> = [
        "3-6", " 5 ", "3/4", "1-8", "6-3", "0-2", "9", "3-9", "three", "", "2-", "003-004",
    ]
    .iter()
    .map(|t| {
        let got = channel_range_from_text(t, 8)
            .map_or("no".to_string(), |p| format!("{}+{}", p.first, p.count));
        format!("{t:?}={got}")
    })
    .collect();
    println!("{read:?}");
    assert_eq!(
        read.join(" "),
        "\"3-6\"=2+4 \" 5 \"=4+1 \"3/4\"=2+2 \"1-8\"=0+8 \"6-3\"=no \"0-2\"=no \"9\"=no \"3-9\"=no \
         \"three\"=no \"\"=no \"2-\"=no \"003-004\"=2+2"
    );
    assert_eq!(
        channel_range_from_text("3\u{2013}4", 8),
        Some(SourcePick { first: 2, count: 2 }),
        "an en dash too"
    );
}

#[test]
fn the_picks_are_all_then_the_pairs_then_each_channel_alone() {
    let six: Vec<String> = source_choices(6)
        .iter()
        .map(|p| source_pick_label(*p, 6))
        .collect();
    assert_eq!(
        six,
        [
            "All (1-6)",
            "1/2",
            "3/4",
            "5/6",
            "1 (mono)",
            "2 (mono)",
            "3 (mono)",
            "4 (mono)",
            "5 (mono)",
            "6 (mono)"
        ]
    );
    let two: Vec<String> = source_choices(2)
        .iter()
        .map(|p| source_pick_label(*p, 2))
        .collect();
    assert_eq!(
        two,
        ["All (1/2)", "1 (mono)", "2 (mono)"],
        "no pairs on a pair"
    );
    assert_eq!(
        source_pick_label(SourcePick { first: 2, count: 0 }, 6),
        "3-6"
    );
    assert_eq!(destination_starts(2, 6), [0, 2, 4, 1, 3]);
    assert_eq!(
        destination_starts(8, 6),
        [0],
        "too wide: the first channel only"
    );
    assert_eq!(
        send_reach(4, 1, 6),
        2,
        "a mono pick reaches the pair it lands on"
    );
    assert_eq!(send_reach(0, 0, 6), 6);
    assert_eq!(route_label(2, 2, 0, 6, 4), "3/4\u{2192}1/2");
    assert_eq!(route_label(4, 1, 0, 6, 2), "5\u{2192}1/2");
}

fn items(rows: &[MenuRow]) -> Vec<(u32, String, Option<bool>)> {
    rows.iter()
        .filter_map(|r| match r {
            MenuRow::Item {
                id, label, checked, ..
            } => Some((*id, label.clone(), *checked)),
            _ => None,
        })
        .collect()
}

#[test]
fn the_route_menu_asks_from_and_into_and_a_pick_keeps_its_landing_when_it_fits() {
    let route = Route {
        from_name: "this track".into(),
        into_name: "the folder".into(),
        src_width: 6,
        dst_width: 2,
        pick: SourcePick::default(),
        dst_first: 0,
    };
    let rows = rmenu::rows(&route, 1000);
    let it = items(&rows);
    println!("{it:?}");
    let id = |label: &str| {
        it.iter()
            .find(|(_, l, _)| l == label)
            .map(|(i, ..)| *i)
            .unwrap()
    };
    assert!(rows.contains(&MenuRow::Header("From this track".into())));
    assert!(rows.contains(&MenuRow::Header("Into the folder".into())));
    assert_eq!(it[0].2, Some(true), "All, ticked");
    assert_eq!(
        rmenu::choice(id("3/4"), &route, 1000),
        Some(RouteChoice::Apply(SourcePick { first: 2, count: 2 }, 0)),
        "3/4 of six onto the folder's 1/2"
    );
    assert_eq!(rmenu::choice(5, &route, 1000), None, "not one of its items");
    assert_eq!(
        rmenu::choice(id("Range\u{2026}"), &route, 1000),
        Some(RouteChoice::TypeRange),
        "a range is typed first"
    );
}

#[test]
fn a_typed_range_shows_ticked_on_the_range_item() {
    let route = Route {
        from_name: "Kit".into(),
        into_name: "Bus".into(),
        src_width: 8,
        dst_width: 8,
        pick: SourcePick { first: 2, count: 4 },
        dst_first: 0,
    };
    let it = items(&rmenu::rows(&route, 1000));
    let range = it
        .iter()
        .find(|(_, l, _)| l.starts_with("Range\u{2026}"))
        .unwrap();
    assert_eq!(range.1, "Range\u{2026}  3-6");
    assert_eq!(range.2, Some(true));
    // A range typed for a destination of two keeps a start that fits.
    assert_eq!(
        rmenu::typed(SourcePick { first: 4, count: 1 }, &route),
        (SourcePick { first: 4, count: 1 }, 0)
    );
}

#[test]
fn the_range_prompt_offers_what_the_route_takes_and_a_refusal_says_why() {
    use zonus_app_core::channel_picks::{range_prompt, range_refusal};
    let (msg, text) = range_prompt(SourcePick { first: 2, count: 2 }, 6);
    assert_eq!(text, "3-4");
    assert!(msg.ends_with("Channels 1 to 6."), "{msg}");
    assert_eq!(range_prompt(SourcePick::default(), 6).1, "1-6", "all of it");
    assert_eq!(range_prompt(SourcePick { first: 4, count: 1 }, 6).1, "5");
    assert!(range_refusal(" 9 ", 6).starts_with("\"9\" is not a range"));
}
