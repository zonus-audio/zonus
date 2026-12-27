//! A hosted plug-in's state on its box (C++ `snapshotPluginStates`, BG-5): what the running
//! instance holds -- here a value its own editor moved, which no box write followed -- is written
//! onto the device's box before the project is saved, so the file has it, and before the device is
//! removed, so an undo brings it back as it was.

use zonus_model::base64;
use zonus_model::plugin::{DeviceState, PluginRef};
use zonus_model::project::Project;

use crate::devices_fixture;
use devices_fixture::*;

/// The state on box `d`, decoded.
fn state_on_box(p: &Project, d: zonus_box::Uuid) -> String {
    let b = p.graph().get_box(d).expect("the device's box");
    let state = DeviceState::of(b).expect("a state that reads");
    String::from_utf8(state.data().to_vec()).unwrap_or_default()
}

#[test]
fn a_save_writes_the_running_plug_ins_state_onto_its_box() {
    let (mut p, t) = project("state-save");
    let d = p.add_plugin_effect(t, &PluginRef::new("clap", "fake.gain", "Fake Gain"));
    let mut rig = live_rig(FakeFactory::default());
    rig.handle.rebuild(&mut p).unwrap();
    p.set_device_runtime(Some(Box::new(rig.handle.running_devices())));
    // Its own editor moves it: the instance holds 0.3, the box still its 1.0.
    assert!(rig.handle.running_devices().set_param_live(d, "gain", 0.3));
    let folder =
        std::env::temp_dir().join(format!("zonus-device-state-{}.zproj", std::process::id()));
    let _ = std::fs::remove_dir_all(&folder);
    zonus_model::bundle::save_folder(&mut p, SR, &folder).expect("saved");
    assert_eq!(
        state_on_box(&p, d),
        "gain=0.3",
        "the save snapshotted the running instance onto the box"
    );
    let saved = std::fs::read_to_string(folder.join("project.json")).expect("the manifest");
    let encoded = base64::encode(b"gain=0.3");
    assert!(saved.contains(&encoded), "and the file has it: {encoded}");
    let _ = std::fs::remove_dir_all(&folder);
}

#[test]
fn a_removed_plug_in_brought_back_by_undo_keeps_its_state_on_its_box() {
    let (mut p, t) = project("state-undo");
    let d = p.add_plugin_effect(t, &PluginRef::new("clap", "fake.gain", "Fake Gain"));
    let mut rig = live_rig(FakeFactory::default());
    rig.handle.rebuild(&mut p).unwrap();
    p.set_device_runtime(Some(Box::new(rig.handle.running_devices())));
    assert!(rig.handle.running_devices().set_param_live(d, "gain", 0.3));
    p.remove_effect(t, d);
    assert!(p.effect_ids(t).is_empty(), "removed");
    p.undo();
    assert_eq!(p.effect_ids(t), [d], "brought back");
    assert_eq!(
        state_on_box(&p, d),
        "gain=0.3",
        "with the state it had when it was removed"
    );
}
