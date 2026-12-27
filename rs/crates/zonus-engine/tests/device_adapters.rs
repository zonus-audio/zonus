//! The model's two views of devices answered from the plugin side: the playing devices as the
//! project's `DeviceRuntime` (what a save or a removal writes down, running or a stand-in, the
//! processor's facts, a parameter's axis and value) and a `DeviceFactory` as its `DeviceCatalog`
//! (the "+" insert seeds a Device box from a fresh device).

use zonus_box::Uuid;
use zonus_engine::device_adapters::{FactoryCatalog, sidechain_facts};
use zonus_model::plugin::{DeviceState, PluginRef};
use zonus_model::project::{DeviceRuntime, OutputBus, Project, SidechainInputFacts};
use zonus_model::schema::key;
use zonus_plugin_api::fake::GAIN;
use zonus_plugin_api::zonus::SidechainInput;
use zonus_plugin_api::{AudioPort, AudioPortLayout};

use crate::devices_fixture;
use devices_fixture::*;

#[test]
fn the_playing_devices_answer_the_model() {
    let (mut p, t) = project("adapters");
    let d = p.add_plugin_effect(t, &PluginRef::new("clap", "fake.gain", "Fake Gain"));
    p.set_effect_param(d, "gain", 0.25); // a gain of 0.5
    let gone = p.add_plugin_effect(t, &PluginRef::new("clap", "no.such.plugin", "Lost"));
    let mut rig = live_rig(FakeFactory::default());
    rig.handle.rebuild(&mut p).unwrap();
    let rt = rig.handle.running_devices();
    p.set_device_runtime(Some(Box::new(rig.handle.running_devices())));

    let (db, gb) = (
        p.graph().get_box(d).unwrap().clone(),
        p.graph().get_box(gone).unwrap().clone(),
    );
    assert_eq!(
        (rt.running(&db), rt.running(&gb)),
        (Some(false), Some(true))
    );
    let facts = rt.processor(&db).expect("its facts");
    assert!(facts.accepts_midi && facts.produces_midi, "{facts:?}");
    assert!(facts.sidechain_inputs.is_empty(), "no sidechain: {facts:?}");
    assert_eq!(
        facts.outputs,
        vec![OutputBus {
            name: "Out".into(),
            count: 2
        }]
    );

    // A hosted plug-in's parameter is read on its own 0..1 axis, through the model.
    let value = p.live_automation_value(d, "param.gain");
    assert_eq!(value, Some(0.25), "the normalised value the box stores");
    let axis = p.automation_axis(d, "param.gain").expect("an axis");
    assert_eq!((axis.start, axis.end), (0.0, 1.0));

    // A save writes down a hosted plug-in's whole state; a stand-in's box already holds its own.
    p.snapshot_plugin_states_for(t);
    assert_eq!(
        DeviceState::of(p.graph().get_box(d).unwrap()),
        Some(DeviceState::of_data(b"gain=0.5")),
        "the plug-in's own blob"
    );
    assert!(
        p.graph()
            .get_box(gone)
            .unwrap()
            .get(key::PLUGIN_STATE)
            .is_void(),
        "nothing invented for the stand-in"
    );

    // While the GUI holds the devices, the model hears nothing rather than blocking.
    let held = rig.handle.devices_mut();
    assert!(held.is_some());
    assert_eq!(rt.running(&db), None);
}

/// A running device's sidechain inputs (C++ `getBusCount (true) - 1`), for the app's sidechain
/// picker: a hosted plug-in's are counted past its main input, unnamed and not switched on.
#[test]
fn a_running_devices_sidechain_inputs_are_its_inputs_past_the_main() {
    let (mut p, t) = project("adapters-sidechain");
    let d = p.add_plugin_effect(t, &PluginRef::new("clap", "fake.gain.sc", "Fake Gain SC"));
    let mut rig = live_rig(FakeFactory::default());
    rig.handle.rebuild(&mut p).unwrap();
    let rt = rig.handle.running_devices();
    let facts = rt
        .processor(p.graph().get_box(d).unwrap())
        .expect("its facts");
    assert_eq!(
        facts.sidechain_inputs,
        vec![SidechainInputFacts::default()],
        "one, unnamed, off: {facts:?}"
    );
}

/// A Zonus device names its sidechains and says which listen, in input order; a port it does not
/// describe, and every port of another plug-in, gets an empty name and off.
#[test]
fn sidechain_facts_take_the_devices_names_in_input_order() {
    let port = |name: &str, main| AudioPort {
        name: name.into(),
        channels: 2,
        main,
        sidechain: !main,
    };
    let ports = AudioPortLayout {
        inputs: vec![port("Main", true), port("A", false), port("B", false)],
        outputs: vec![port("Out", true)],
    };
    let named = [SidechainInput {
        name: "Band 3".into(),
        in_use: true,
    }];
    let got = sidechain_facts(&ports, &named);
    let want = vec![
        SidechainInputFacts {
            name: "Band 3".into(),
            in_use: true,
        },
        SidechainInputFacts::default(),
    ];
    assert_eq!(got, want);
    assert_eq!(
        sidechain_facts(&ports, &[]).len(),
        2,
        "a hosted plug-in: counted, unnamed"
    );
    let instrument = AudioPortLayout {
        inputs: vec![],
        outputs: ports.outputs.clone(),
    };
    assert!(
        sidechain_facts(&instrument, &named).is_empty(),
        "no inputs, no sidechains"
    );
}

/// A drag's live value (C++ `setValueNotifyingHost` inside a gesture): handed to the playing
/// instance, clamped to the parameter's range, while the box -- the undo step the release writes --
/// is untouched. The instance delivers it to its processor at the next block (the CLAP and VST3
/// hosts queue it); the fake gain's processor reads only what it was activated with, so the proof
/// stops at the instance.
#[test]
fn a_live_parameter_reaches_the_playing_instance_and_not_the_box() {
    let (mut p, t) = project("adapters-live");
    let d = p.add_plugin_effect(t, &PluginRef::new("clap", "fake.gain", "Fake Gain"));
    let mut rig = live_rig(FakeFactory::default());
    rig.handle.rebuild(&mut p).unwrap();
    let rt = rig.handle.running_devices();
    let props = |p: &Project| {
        let b = p.graph().get_box(d).unwrap();
        b.properties()
            .map(|(k, v)| format!("{k}={}", v.to_text()))
            .collect::<Vec<_>>()
    };
    let before = props(&p);
    let gain = |rig: &mut LiveRig| {
        let mut set = rig.handle.devices_mut().unwrap();
        set.get_mut(d)
            .unwrap()
            .instance_mut()
            .unwrap()
            .param_value(GAIN)
    };

    assert!(rt.set_param_live(d, "gain", 0.25));
    assert_eq!(gain(&mut rig), Some(0.25), "the instance holds it");
    assert_eq!(props(&p), before, "the box keeps its value");
    assert!(rt.set_param_live(d, "gain", 9.0));
    assert_eq!(gain(&mut rig), Some(2.0), "clamped to the range's top");

    let refused = (
        rt.set_param_live(d, "no.such", 1.0),
        rt.set_param_live(zonus_box::Uuid::nil(), "gain", 1.0),
    );
    assert_eq!(
        refused,
        (false, false),
        "an unknown key, a box with no device"
    );
    let held = rig.handle.devices_mut();
    assert!(held.is_some());
    assert!(
        !rt.set_param_live(d, "gain", 1.0),
        "while the GUI holds the devices"
    );
}

/// A copy of a built-in device's block (C++ `FxChainPanel::copySelectedBlock`) takes the RUNNING
/// device's whole state -- a change only the instance knows included -- and nothing from a hosted
/// plug-in or from a project with no devices playing.
#[test]
fn a_running_built_in_devices_whole_state_is_read_for_a_copy() {
    let (mut p, t) = project("adapters-copy");
    let native = p.add_effect(t, "fakegain");
    let hosted = p.add_plugin_effect(t, &PluginRef::new("clap", "fake.gain", "Fake Gain"));
    let stand_in = p.add_effect(t, "nosuch"); // the catalog offers it, the factory cannot make it
    assert!(!stand_in.is_nil());
    assert_eq!(p.device_whole_state(native), None, "nothing plays yet");
    let mut rig = live_rig(FakeFactory::default());
    rig.handle.rebuild(&mut p).unwrap();
    let rt = rig.handle.running_devices();
    p.set_device_runtime(Some(Box::new(rig.handle.running_devices())));
    assert!(
        rt.set_param_live(native, "gain", 0.25),
        "a change the box does not hold"
    );
    let got = (
        p.device_whole_state(native).map(String::from_utf8),
        p.device_whole_state(hosted),
        p.device_whole_state(stand_in),
    );
    assert_eq!(
        got,
        (Some(Ok("gain=0.25".to_string())), None, None),
        "the playing built-in's own state, decoded; none for a hosted plug-in or a stand-in"
    );
}

#[test]
fn a_factory_seeds_a_built_in_devices_box() {
    let mut p = Project::new();
    p.set_sample_rate(SR);
    p.set_device_catalog(Some(Box::new(FactoryCatalog::new(Box::new(
        FakeFactory::default(),
    )))));
    let t = p.add_track("T", Uuid::nil());
    let d = p.add_effect(t, "fakegain");
    assert!(!d.is_nil(), "the catalog made it");
    let b = p.graph().get_box(d).unwrap();
    assert_eq!(
        b.get("param.gain").to_double(),
        1.0,
        "its default, by its key"
    );
    // A state that is not a parameter tree is kept whole (C++ `stateBeyondParams`).
    assert_eq!(DeviceState::of(b), Some(DeviceState::of_data(b"gain=1")));
    assert!(
        p.add_effect(t, "nosuch").is_nil(),
        "nothing the factory cannot make"
    );
}
