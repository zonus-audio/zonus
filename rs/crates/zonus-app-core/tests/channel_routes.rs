//! Where a track's channels go and which never arrive (C++ `model/ChannelRoutes`, the MC-3 cases
//! of `Tests_MultichannelUi` and `Tests_RoutingMatrix`): a clip wider than the track, an input wider
//! than it, the channels no route takes; nothing for a VCA or a track with no route at all.

use zonus_app_core::channel_routes::{RouteFacts, lost_channels, parent_route_label};
use zonus_box::Uuid;
use zonus_model::project::{Project, SendChannels};

#[test]
fn a_clip_wider_than_the_track_loses_channels_and_says_which() {
    let mut p = Project::new();
    p.ensure_master_track();
    let narrow = p.add_track("Narrow", Uuid::nil());
    let poly = RouteFacts {
        clip_outputs: vec![("Poly".into(), 8)],
        input_count: 0,
        ..RouteFacts::default()
    };
    let lost = lost_channels(&p, narrow, &poly);
    println!("{lost:?}");
    assert_eq!((lost.in_clips, lost.unrouted), (6, 0));
    assert!(lost.why.contains("\"Poly\" plays 8 channels"));
    let pair = RouteFacts {
        clip_outputs: vec![("Poly".into(), 2)],
        ..RouteFacts::default()
    };
    assert_eq!(
        lost_channels(&p, narrow, &pair).total(),
        0,
        "a pair of it loses none"
    );
}

#[test]
fn a_wide_track_into_a_stereo_master_loses_the_rest_and_a_send_takes_some() {
    let mut p = Project::new();
    p.ensure_master_track();
    let wide = p.add_track("Wide", Uuid::nil());
    let aux = p.add_track("Aux", Uuid::nil());
    p.set_track_channels(wide, 6);
    let none = RouteFacts::default();
    let to_master = lost_channels(&p, wide, &none);
    println!("{to_master:?}");
    assert_eq!(to_master.unrouted, 4);
    assert!(
        to_master
            .why
            .contains("Channels 3-6 reach nothing: the master takes 1/2"),
        "{}",
        to_master.why
    );
    assert_eq!(parent_route_label(&p, wide), "1/2\u{2192}1/2");
    p.add_send(
        wide,
        aux,
        1.0,
        false,
        0.0,
        SendChannels {
            src_first: 2,
            src_count: 2,
            dst_first: 0,
        },
    );
    let with_send = lost_channels(&p, wide, &none);
    assert_eq!(with_send.unrouted, 2);
    assert!(with_send.why.contains("Channels 5/6"), "{}", with_send.why);

    // No route at all is the OUT pad's to report; a VCA carries nothing to lose.
    p.set_master_send(wide, false);
    p.remove_send(wide, 0);
    let vca = p.add_vca_track("VCA");
    assert_eq!(lost_channels(&p, wide, &none).total(), 0);
    assert_eq!(lost_channels(&p, vca, &none).total(), 0);
}

#[test]
fn a_four_channel_master_on_a_stereo_bus_and_an_input_wider_than_the_track() {
    let mut p = Project::new();
    p.ensure_master_track();
    let master = p.master_track().unwrap();
    p.set_track_channels(master, 4);
    let bus = RouteFacts {
        master_bus_width: 2,
        ..RouteFacts::default()
    };
    let lost = lost_channels(&p, master, &bus);
    assert_eq!(lost.unrouted, 2);
    assert!(
        lost.why.contains("the output bus is 2 wide"),
        "{}",
        lost.why
    );

    let t = p.add_track("Mic", Uuid::nil());
    let input = RouteFacts {
        input_count: 4,
        ..RouteFacts::default()
    };
    let lost = lost_channels(&p, t, &input);
    assert_eq!((lost.in_input, lost.total()), (2, 2), "recorded, not heard");
}

#[test]
fn hardware_sends_carry_what_they_resolve_to() {
    let mut p = Project::new();
    p.ensure_master_track();
    let t = p.add_track("Six", Uuid::nil());
    p.set_track_channels(t, 6);
    p.set_master_send(t, false);
    let ch = |a, b| SendChannels {
        src_first: a,
        src_count: b,
        dst_first: 0,
    };
    p.add_hw_send(t, "Phones", 1.0, false, 0.0, ch(4, 1));
    p.add_hw_send(t, "Talkback", 1.0, false, 0.0, ch(4, 2));
    let facts = RouteFacts {
        hw_send_outputs: vec![2, 1],
        ..RouteFacts::default()
    };
    let lost = lost_channels(&p, t, &facts);
    println!("{lost:?}");
    assert_eq!(lost.unrouted, 4);
    assert!(lost.why.contains("Channels 1-4"), "{}", lost.why);
    let unbound = RouteFacts {
        hw_send_outputs: vec![0, 0],
        ..RouteFacts::default()
    };
    assert_eq!(
        lost_channels(&p, t, &unbound).unrouted,
        0,
        "unbound busses carry nothing, so no route at all: the OUT pad's to report"
    );
}
