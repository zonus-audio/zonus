//! A playing Zonus device's miniature as the mixer asks for it (C++ `DeviceLibrary::miniView` and
//! its handles): drawn into B, G, R, A pixels, its handles and what dragging one sets -- and false,
//! None or nothing from a plug-in without one, a device not playing, and while the GUI holds the
//! devices.

use crate::devices_fixture;
use devices_fixture::*;
use zonus_model::plugin::PluginRef;

fn rig(ids: &[&str]) -> (LiveRig, Vec<zonus_box::Uuid>) {
    let (mut p, t) = project("mini-view");
    let devices = ids
        .iter()
        .map(|id| p.add_plugin_effect(t, &PluginRef::new("clap", id, id)))
        .collect();
    let mut rig = live_rig(FakeFactory::default());
    rig.handle.rebuild(&mut p).unwrap();
    (rig, devices)
}

#[test]
fn a_zonus_devices_miniature_is_drawn_and_dragged_through_the_running_devices() {
    let (mut rig, d) = rig(&["fake.mini", "fake.mini.live"]);
    let rt = rig.handle.running_devices();
    let flags = [d[0], d[1]].map(|d| (rt.has_mini_view(d), rt.mini_view_is_live(d)));
    assert_eq!(
        flags,
        [(true, false), (true, true)],
        "drawn; cached, then live"
    );

    let (w, h) = (6, 4);
    let px = rt
        .render_mini_view(d[0], w, h, 0x8011_2233)
        .expect("a picture");
    assert_eq!(
        px.len(),
        (w * h * 4) as usize,
        "w * h * 4 bytes, no padding"
    );
    assert_eq!(
        &px[..4],
        &[0x33, 0x22, 0x11, 0x80],
        "B, G, R, A over the background"
    );
    assert_eq!(
        rt.render_mini_view(d[0], 0, h, 0),
        None,
        "an empty size draws nothing"
    );

    let handles = [(0, 1), (5, 1), (9, 1)].map(|(x, y)| rt.mini_view_handle_at(d[0], w, h, x, y));
    assert_eq!(handles, [Some(0), Some(1), None], "left, right, outside");
    assert_eq!(
        rt.mini_view_drag_to(d[0], 0, w, h, 2, 1),
        vec![("gain".to_string(), 0.25)],
        "the device's key and plain value for the app to write"
    );

    let held = rig.handle.devices_mut();
    assert!(held.is_some());
    assert!(
        !rt.has_mini_view(d[0]),
        "while the GUI holds the devices: nothing, not a block"
    );
}

#[test]
fn a_device_without_a_miniature_answers_nothing() {
    let (rig, d) = rig(&["fake.gain", "no.such.plugin"]);
    let rt = rig.handle.running_devices();
    for (what, d) in [
        ("a plug-in without one", d[0]),
        ("a stand-in", d[1]),
        ("no device", zonus_box::Uuid::nil()),
    ] {
        let got = (
            rt.has_mini_view(d),
            rt.mini_view_is_live(d),
            rt.render_mini_view(d, 4, 4, 0).is_some(),
            rt.mini_view_handle_at(d, 4, 4, 1, 1),
            rt.mini_view_drag_to(d, 0, 4, 4, 1, 1).len(),
        );
        assert_eq!(got, (false, false, false, None, 0), "{what}");
    }
}
