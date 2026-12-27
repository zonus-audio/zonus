//! An FX panel slider heard while it is dragged (C++ `FxChainPanel` writing the running device's
//! mix and the tree's return): the value reaches the audio at the next block with no box write
//! and no rebuild, and the next rebuild plays the box again.

use crate::devices_fixture;
use devices_fixture::*;
use zonus_model::plugin::PluginRef;

/// The last sample of the next two blocks.
fn level(rig: &mut LiveRig) -> f32 {
    let out = rig.play(2);
    out[out.len() - 1]
}

/// The fixture's 0.5 DC clip through a hosted fake gain turned all the way down (silent wet).
fn rig_with_a_silent_device(
    name: &str,
) -> (
    LiveRig,
    zonus_model::project::Project,
    zonus_box::Uuid,
    zonus_box::Uuid,
) {
    let (mut p, t) = project(name);
    let d = p.add_plugin_effect(t, &PluginRef::new("clap", "fake.gain", "Fake Gain"));
    p.set_effect_param(d, "gain", 0.0);
    let mut rig = live_rig(FakeFactory::default());
    rig.handle.rebuild(&mut p).unwrap();
    rig.handle.transport().play();
    rig.play(1);
    (rig, p, t, d)
}

#[test]
fn a_devices_mix_dragged_live_is_heard_at_once_and_the_box_keeps_its_own() {
    let (mut rig, mut p, _, d) = rig_with_a_silent_device("fx-live-mix");
    let wet = level(&mut rig);
    assert!(wet.abs() < 1e-6, "fully wet, the silent device: {wet}");

    assert!(rig.handle.set_effect_mix_live(d, 0.5));
    let half = level(&mut rig);
    assert!(
        (half - 0.25).abs() < 1e-6,
        "half dry: 0.5 * 0.5, got {half}"
    );
    let mix = p
        .graph()
        .get_box(d)
        .unwrap()
        .get(zonus_model::schema::key::MIX)
        .to_double();
    assert_eq!(mix, 1.0, "the box keeps its own mix");

    rig.handle.rebuild(&mut p).unwrap();
    let back = level(&mut rig);
    assert!(
        back.abs() < 1e-6,
        "the next rebuild plays the box again: {back}"
    );
    assert!(
        !rig.handle.set_effect_mix_live(zonus_box::Uuid::nil(), 0.5),
        "no such device"
    );
}

#[test]
fn a_trees_return_dragged_live_is_heard_at_once() {
    let (mut p, t) = project("fx-live-tree");
    p.add_plugin_effect(t, &PluginRef::new("clap", "fake.gain", "Fake Gain")); // unity: the tree returns the signal
    let tree = p.fx_tree_ids(t)[0];
    let mut rig = live_rig(FakeFactory::default());
    rig.handle.rebuild(&mut p).unwrap();
    rig.handle.transport().play();
    rig.play(1);
    let full = level(&mut rig);
    assert!((full - 0.5).abs() < 1e-6, "returned whole: {full}");

    assert!(rig.handle.set_tree_return_live(t, tree, 0.5));
    let half = level(&mut rig);
    assert!((half - 0.25).abs() < 1e-6, "returned at half: {half}");
    assert!(
        (p.fx_tree_wet(tree) - 1.0).abs() < 1e-6,
        "the box keeps its own level"
    );
    let refused = (
        rig.handle
            .set_tree_return_live(t, zonus_box::Uuid::nil(), 0.5),
        rig.handle
            .set_tree_return_live(zonus_box::Uuid::nil(), tree, 0.5),
    );
    assert_eq!(refused, (false, false), "no such tree; not that track's");
}

/// The channels each playing device runs on, for the FX panel (C++ `deviceWidth`): on a
/// four-channel track a stereo device's default window is two, "all channels" is narrowed to its
/// stereo main port, and a window of one is one.
#[test]
fn the_playing_devices_report_the_channels_they_run_on() {
    let (mut p, t) = project("fx-widths");
    p.set_track_channels(t, 4);
    let d = ["Default", "All", "One"]
        .map(|n| p.add_plugin_effect(t, &PluginRef::new("clap", "fake.gain", n)));
    p.set_effect_channel_count(d[1], zonus_model::project::ALL_CHANNELS);
    p.set_effect_channel_count(d[2], 1);
    let mut rig = live_rig(FakeFactory::default());
    rig.handle.rebuild(&mut p).unwrap();
    let widths = rig.handle.device_widths();
    let got = d.map(|id| widths.iter().find(|(b, _)| *b == id).map(|(_, w)| *w));
    assert_eq!(got, [Some(2), Some(2), Some(1)], "all widths: {widths:?}");
}

/// What the playing device answers for its gain now.
fn gain_now(rig: &mut LiveRig, d: zonus_box::Uuid) -> Option<f64> {
    let set = rig.handle.devices_mut()?;
    set.get(d)?.param_value(zonus_plugin_api::fake::GAIN)
}

#[test]
fn a_bypassed_device_still_takes_a_parameter_set_on_its_box() {
    let (mut p, t) = project("fx-live-bypassed-param");
    let d = p.add_plugin_effect(t, &PluginRef::new("clap", "fake.gain", "Fake Gain"));
    let mut rig = live_rig(FakeFactory::default());
    rig.handle.rebuild(&mut p).unwrap();
    rig.handle.transport().play();
    rig.play(1);

    p.set_effect_bypassed(d, true);
    rig.handle.rebuild(&mut p).unwrap();
    rig.play(1);
    p.set_effect_param(d, "gain", 0.25);
    rig.handle.rebuild(&mut p).unwrap();
    let dry = level(&mut rig);
    assert_eq!(dry, 0.5, "bypassed, the input passes untouched");
    let live = gain_now(&mut rig, d);

    // Whatever it answered, the value is in place from the first sample once the bypass is off.
    p.set_effect_bypassed(d, false);
    rig.handle.rebuild(&mut p).unwrap();
    let wet = rig.play(1);
    assert_eq!((wet[0], wet[wet.len() - 1]), (0.25, 0.25));
    assert_eq!(live, Some(0.5), "bypassed, it answers the value it was set");
}

#[test]
fn a_device_in_a_bypassed_chain_still_takes_a_parameter_set_on_its_box() {
    let (mut p, t) = project("fx-live-bypassed-chain-param");
    let d = p.add_plugin_effect(t, &PluginRef::new("clap", "fake.gain", "Fake Gain"));
    let mut rig = live_rig(FakeFactory::default());
    p.set_fx_chain_bypassed(t, true);
    rig.handle.rebuild(&mut p).unwrap();
    rig.handle.transport().play();
    rig.play(2);
    p.set_effect_param(d, "gain", 0.25);
    rig.handle.rebuild(&mut p).unwrap();
    assert_eq!(level(&mut rig), 0.5, "the chain passes its input");
    assert_eq!(gain_now(&mut rig, d), Some(0.5));
}
