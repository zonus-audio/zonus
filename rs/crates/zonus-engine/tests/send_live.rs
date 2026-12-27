//! A send dragged live (C++ `Track::setSendGainLive` / `setSendPanLive`, from the mixer's send
//! knobs): the engine hears the new level on the next block, from the message thread, with no
//! rebuild; the box is written once on release, and the next rebuild plays what the box holds.

use zonus_box::Uuid;
use zonus_model::project::SendChannels;

use crate::devices_fixture::{FakeFactory, LiveRig, live_rig, project};

/// A track sending post-fader to a bus, on a live rig, playing: the rig, the track and the bus.
fn sending(name: &str) -> (LiveRig, zonus_model::project::Project, Uuid, Uuid) {
    let (mut p, t) = project(name);
    let bus = p.add_track("Bus", Uuid::nil());
    assert_eq!(
        p.add_send(t, bus, 1.0, false, 0.0, SendChannels::default()),
        0
    );
    let mut rig = live_rig(FakeFactory::default());
    rig.handle.rebuild(&mut p).unwrap();
    rig.handle.transport().play();
    (rig, p, t, bus)
}

/// The bus's level over the next `blocks` blocks.
fn bus_peak(rig: &mut LiveRig, bus: Uuid, blocks: usize) -> f32 {
    let params = std::sync::Arc::clone(rig.handle.track_params(bus).unwrap());
    params.meter.read_peak(0);
    rig.play(blocks);
    params.meter.read_peak(0)
}

#[test]
fn a_send_dragged_live_is_heard_at_once_and_a_rebuild_plays_the_box_again() {
    let (mut rig, mut p, t, bus) = sending("send-live");
    let full = bus_peak(&mut rig, bus, 2);
    assert!(full > 0.1, "the bus hears the send: {full}");

    assert!(
        rig.handle.set_send_gain_live(t, 0, 0.0),
        "the send is there"
    );
    let dragged = bus_peak(&mut rig, bus, 2);
    assert_eq!(dragged, 0.0, "silent on the next block, no rebuild");
    assert!(
        !rig.handle.set_send_gain_live(t, 7, 0.0),
        "a send the track does not have is refused"
    );

    rig.handle.rebuild(&mut p).unwrap();
    let back = bus_peak(&mut rig, bus, 2);
    assert!(
        (back - full).abs() < 1e-4,
        "a rebuild plays the box's gain again: {back}, was {full}"
    );
}

#[test]
fn a_send_panned_live_moves_between_the_sides() {
    let (mut rig, _p, t, bus) = sending("send-pan");
    let params = std::sync::Arc::clone(rig.handle.track_params(bus).unwrap());
    assert!(rig.handle.set_send_pan_live(t, 0, 1.0));
    rig.play(2);
    let (l, r) = (params.meter.read_peak(0), params.meter.read_peak(1));
    assert!(r > 0.1 && l < r * 0.01, "hard right: left {l}, right {r}");
}
