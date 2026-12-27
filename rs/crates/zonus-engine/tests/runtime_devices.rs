//! A project's Device boxes become the devices the engine plays (C++ `Project::reconcileFx`): made
//! through the `DeviceFactory` the app hands the runtime, the box's state loaded, its saved values
//! applied over it, its flags and its place in the tree honoured; a device this machine cannot make
//! is a stand-in that is listed and not heard; live, under the allocation guard. Its envelopes play it, once per block; MIDI clips come
//! from their boxes too. The signal is DC from a WAV the clip's box names, so every sample IS the
//! gain the chain applied to it.

use std::sync::Arc;
use zonus_model::plugin::{DeviceState, PluginRef};

use zonus_box::Uuid;
use zonus_engine::automation::Target;
use zonus_engine::engine::Engine;
use zonus_engine::runtime::{build, build_with_devices};
use zonus_engine::transport::Transport;
use zonus_model::automation_curve::AutomationPoint;
use zonus_model::midi_clip::{MidiClip, Note};
use zonus_model::project::Project;
use zonus_model::schema::key;

use crate::devices_fixture;
use devices_fixture::*;

#[test]
fn a_hosted_device_plays_with_its_saved_normalised_value() {
    let (mut p, t) = project("hosted");
    let d = p.add_plugin_effect(t, &PluginRef::new("clap", "fake.gain", "Fake Gain"));
    // A hosted parameter is stored normalised: 0.25 of the fake's 0..2 is a gain of 0.5.
    p.set_effect_param(d, "gain", 0.25);
    let reference = dry(&mut p);
    let mut f = FakeFactory::default();
    let (wet, devices) = render_with(&mut p, &mut f);
    assert_eq!(
        *f.asked.borrow(),
        ["fake.gain"],
        "the factory was asked by the box's identifier"
    );
    assert!(devices.missing().is_empty(), "{:?}", devices.missing());
    for i in [0, BLOCK, LEN - 1] {
        let r = ratio_at(&wet, &reference, i);
        assert!((r - 0.5).abs() < 1e-6, "sample {i}: ratio {r}, want 0.5");
    }
}

#[test]
fn a_built_in_device_plays_with_its_saved_plain_value_over_its_state() {
    let (mut p, t) = project("native");
    let d = p.add_effect(t, "fakegain");
    assert!(!d.is_nil(), "the catalog made the box");
    p.set_effect_param(d, "gain", 1.5);
    // State first, then the box's parameters over it: they are the truth.
    let state = DeviceState::of_data(b"gain=0.1").to_value();
    p.graph_mut().set(d, key::PLUGIN_STATE, state);
    let reference = dry(&mut p);
    let (wet, devices) = render_with(&mut p, &mut FakeFactory::default());
    assert_eq!(devices.len(), 1);
    let r = ratio_at(&wet, &reference, BLOCK);
    assert!((r - 1.5).abs() < 1e-6, "ratio {r}, want 1.5");
}

#[test]
fn a_device_this_machine_cannot_make_is_listed_and_not_heard() {
    let (mut p, t) = project("missing");
    let d = p.add_effect(t, "nosuch");
    let state = DeviceState::of_data(b"kept").to_value();
    p.graph_mut().set(d, key::PLUGIN_STATE, state);
    let g = p.add_plugin_effect(t, &PluginRef::new("clap", "fake.gain", "Fake Gain"));
    p.set_effect_param(g, "gain", 1.0); // normalised: a gain of 2
    let mut f = FakeFactory::default();
    let reference = {
        let (mut q, u) = project("missing-ref");
        let g = q.add_plugin_effect(u, &PluginRef::new("clap", "fake.gain", "Fake Gain"));
        q.set_effect_param(g, "gain", 1.0);
        render_with(&mut q, &mut FakeFactory::default()).0
    };
    let (wet, devices) = render_with(&mut p, &mut f);
    let missing = devices.missing();
    assert_eq!(missing.len(), 1, "{missing:?}");
    let m = &missing[0];
    assert_eq!(
        (
            m.device_box,
            m.track,
            m.identifier.as_str(),
            m.hosted,
            m.kept_state_bytes
        ),
        (d, t, "nosuch", false, 4),
        "{m:?}"
    );
    let worst = wet
        .iter()
        .zip(&reference)
        .map(|(a, b)| (a - b).abs())
        .fold(0.0f32, f32::max);
    assert!(
        worst == 0.0,
        "the chain sounds as without the stand-in: worst {worst}"
    );
}

#[test]
fn the_boxes_flags_reach_the_device() {
    let (mut p, t) = project("flags");
    let d = p.add_plugin_effect(t, &PluginRef::new("clap", "fake.gain", "Fake Gain"));
    p.set_effect_param(d, "gain", 0.0); // silence when it runs
    p.set_effect_mix(d, 0.25); // wet 0 * 0.25 + dry * 0.75
    let reference = dry(&mut p);
    let (wet, _) = render_with(&mut p, &mut FakeFactory::default());
    let r = ratio_at(&wet, &reference, BLOCK);
    assert!((r - 0.75).abs() < 1e-6, "mix: ratio {r}, want 0.75");

    p.set_effect_bypassed(d, true);
    let (wet, _) = render_with(&mut p, &mut FakeFactory::default());
    let r = ratio_at(&wet, &reference, BLOCK);
    assert!((r - 1.0).abs() < 1e-6, "bypassed: ratio {r}, want 1");

    p.set_effect_bypassed(d, false);
    p.set_fx_chain_bypassed(t, true);
    let (wet, _) = render_with(&mut p, &mut FakeFactory::default());
    let r = ratio_at(&wet, &reference, BLOCK);
    assert!((r - 1.0).abs() < 1e-6, "chain bypassed: ratio {r}, want 1");
}

#[test]
fn a_parameter_envelope_sets_the_device_once_per_block() {
    let (mut p, t) = project("envelope");
    let d = p.add_plugin_effect(t, &PluginRef::new("clap", "fake.gain", "Fake Gain"));
    p.set_effect_param(d, "gain", 0.5);
    let lane = p.add_automation_lane(d, &zonus_model::schema::param_key("gain"));
    // Hosted: the envelope stores normalised values, 0.5 (gain 1) down to 0 (gain 0).
    p.set_automation_points(
        lane,
        vec![
            AutomationPoint::new(0, 0.5),
            AutomationPoint::new(8 * BLOCK as i64, 0.0),
        ],
    );
    let reference = dry(&mut p);

    let mut e = Engine::new(Arc::new(Transport::new()));
    let devices = build_with_devices(&mut p, &mut e, &opts(), &mut FakeFactory::default()).unwrap();
    let targets: Vec<Target> = e
        .tracks()
        .iter()
        .find(|x| x.box_id() == t)
        .unwrap()
        .automation()
        .iter()
        .map(|b| b.target)
        .collect();
    assert!(
        matches!(
            targets.as_slice(),
            [Target::DeviceParam {
                tree: 0,
                device: 0,
                ..
            }]
        ),
        "{targets:?}"
    );
    drop(e);
    drop(devices);

    let (wet, _) = render_with(&mut p, &mut FakeFactory::default());
    let curve = p.automation_curve(lane);
    for b in [0usize, 2, 5, 7, 9] {
        let start = b * BLOCK;
        // The block's first value, held across the block: a parameter is not ramped.
        let want = 2.0 * curve.value_at(start as i64) as f32;
        for i in [start, start + BLOCK - 1] {
            let r = ratio_at(&wet, &reference, i);
            assert!(
                (r - want).abs() < 1e-5,
                "block {b}, sample {i}: ratio {r}, want {want}"
            );
        }
    }
}

#[test]
fn midi_clips_come_from_their_boxes_and_count_towards_the_end() {
    let mut p = Project::new();
    p.set_sample_rate(SR);
    let t = p.add_track("Synth", Uuid::nil());
    let mut clip = MidiClip::default();
    clip.window_length_ticks = 960 * 8; // two bars of 4/4 at 120: 4 s
    clip.add_note(Note {
        start_tick: 0,
        length_ticks: 960,
        note_number: 60,
        velocity: 100,
        channel: 1,
    });
    p.add_midi_clip_box(t, &clip);
    p.ensure_master_track();
    let mut e = Engine::new(Arc::new(Transport::new()));
    build(&mut p, &mut e, &opts()).unwrap();
    let track = e.tracks().iter().find(|x| x.box_id() == t).unwrap();
    assert_eq!(track.midi_clips().len(), 1);
    assert_eq!(track.midi_clips()[0].notes().len(), 1);
    assert_eq!(
        e.content_end(),
        (4.0 * SR) as i64,
        "the clip's end, in samples"
    );
}

/// The live engine: `rebuild` makes the devices through the handle's factory, and a set of
/// devices is held until the tracks running its processors come back from the audio thread.
#[test]
fn the_live_engine_keeps_each_builds_devices_until_its_tracks_return() {
    use zonus_engine::live_callback::split;
    use zonus_io_api::fake::{FakeAudioBackend, FakeDevice};
    use zonus_io_api::{AudioBackend, StreamConfig};

    let (mut p, t) = project("live");
    let d = p.add_plugin_effect(t, &PluginRef::new("clap", "fake.gain", "Fake Gain"));
    p.set_effect_param(d, "gain", 0.25); // a gain of 0.5
    // A held envelope on it, so every block queues the parameter on the audio thread.
    let lane = p.add_automation_lane(d, &zonus_model::schema::param_key("gain"));
    p.set_automation_points(
        lane,
        vec![
            AutomationPoint::new(0, 0.25),
            AutomationPoint::new(LEN as i64, 0.25),
        ],
    );
    let reference = dry(&mut p);

    let device = FakeDevice::interface("fake", 0, 2);
    let dev = device.info.id.clone();
    let backend = FakeAudioBackend::new(vec![device]);
    let (cb, mut handle) = split(Engine::new(Arc::new(Transport::new())));
    let config = StreamConfig {
        sample_rate: SR as u32,
        buffer_frames: BLOCK as u32,
        input_channels: vec![],
        output_channels: vec![0, 1],
    };
    let mut stream = backend.open(&dev, &config, Box::new(cb)).unwrap();
    stream.start().unwrap();
    handle.set_device_factory(Some(Box::new(FakeFactory::default())));

    handle.rebuild(&mut p).unwrap();
    let first = handle.devices_mut().map(|s| s.generation());
    handle.rebuild(&mut p).unwrap();
    let second = handle.devices_mut().map(|s| s.generation());
    assert!(
        matches!((first, second), (Some(a), Some(b)) if a != b && a > 0),
        "every rebuild's instances are a new generation: {first:?} then {second:?}"
    );
    assert_eq!(handle.device_generations(), 2, "nothing has come back yet");
    assert_eq!(handle.devices_mut().map(|s| s.len()), Some(1));

    handle.transport().play();
    let before = zonus_engine::rt_guard::thread_violations();
    backend.pump(&dev, 8);
    let allocated = zonus_engine::rt_guard::thread_violations() - before;
    assert_eq!(allocated, 0, "the blocks allocated {allocated} times");
    handle.collect();
    assert_eq!(
        handle.device_generations(),
        1,
        "the first build's devices went when its tracks came back, the playing one stays"
    );
    let out = backend.take_output(&dev, 0);
    // Past the de-clicker's fade-in after play.
    let i = 4 * BLOCK;
    let r = out[i] / reference[i];
    assert!((r - 0.5).abs() < 1e-5, "sample {i}: ratio {r}, want 0.5");
}

/// A live rig on the fake device: the handle with `factory`, and what pumps it.
/// C++ `reconcileFx` matches devices by box id: an edit that keeps a Device box keeps its
/// instance -- and an editor open in it -- while its changed values reach it in place.
#[test]
fn a_rebuild_keeps_each_devices_instance_and_applies_what_changed() {
    let (mut p, t) = project("reconcile");
    let d = p.add_plugin_effect(t, &PluginRef::new("clap", "fake.gain", "Fake Gain"));
    p.set_effect_param(d, "gain", 0.25); // a gain of 0.5
    let reference = dry(&mut p);
    let f = FakeFactory::default();
    let asked = std::rc::Rc::clone(&f.asked);
    let mut rig = live_rig(f);

    rig.handle.rebuild(&mut p).unwrap();
    let made = rig.made_in(d);
    rig.handle.transport().play();
    rig.play(4);

    // An edit elsewhere and a new value on the device: one rebuild.
    p.set_track_name(t, "Renamed");
    p.set_effect_param(d, "gain", 0.75); // a gain of 1.5
    rig.handle.rebuild(&mut p).unwrap();
    assert_eq!(rig.made_in(d), made, "the same instance: made in {made:?}");
    assert_eq!(
        asked.borrow().len(),
        1,
        "the factory was asked once: {:?}",
        asked.borrow()
    );
    let out = rig.play(4);
    let i = 2 * BLOCK; // a block after the handover
    let r = out[i] / reference[4 * BLOCK + i];
    assert!(
        (r - 1.5).abs() < 1e-5,
        "the new value is heard: ratio {r}, want 1.5"
    );
    assert_eq!(
        rig.handle.device_generations(),
        1,
        "the old build's set went"
    );
}

#[test]
fn a_rebuild_makes_what_is_new_and_lets_go_of_what_is_gone() {
    let (mut p, t) = project("reconcile-edit");
    let a = p.add_plugin_effect(t, &PluginRef::new("clap", "fake.gain", "Fake Gain"));
    let f = FakeFactory::default();
    let asked = std::rc::Rc::clone(&f.asked);
    let mut rig = live_rig(f);
    rig.handle.rebuild(&mut p).unwrap();
    rig.play(2);

    // A second device, and the first one's plug-in swapped for one this machine cannot make.
    let b = p.add_plugin_effect(t, &PluginRef::new("clap", "fake.gain", "Fake Gain"));
    rig.handle.rebuild(&mut p).unwrap();
    assert_eq!(
        asked.borrow().len(),
        2,
        "only the new one was made: {:?}",
        asked.borrow()
    );
    assert!(
        rig.made_in(b) > rig.made_in(a),
        "{:?} after {:?}",
        rig.made_in(b),
        rig.made_in(a)
    );
    rig.play(2);

    let other = PluginRef::new("clap", "no.such.plugin", "Lost");
    p.graph_mut().set(a, key::PLUGIN, other.to_value());
    p.remove_effect(t, b);
    rig.handle.rebuild(&mut p).unwrap();
    rig.play(2);
    let set = rig.handle.devices_mut().unwrap();
    assert!(set.get(b).is_none(), "the removed device is gone");
    assert_eq!(
        set.missing()
            .iter()
            .map(|m| m.identifier.as_str())
            .collect::<Vec<_>>(),
        ["clap:no.such.plugin"],
        "a device whose plug-in changed is made again"
    );
    drop(set);
    assert_eq!(rig.handle.device_generations(), 1);
}

/// A project whose device box names a sidechain source reaches the engine with that feed wired:
/// built from the boxes by the path the app and the oracle take (`build_with_devices`, which hands
/// the tracks to the engine and prepares them again). Since commit 2fae9843 every such build wiped
/// its sources and the device heard silence (found 2026-11-24 by the device corpus).
#[test]
fn a_sidechain_source_named_by_a_device_box_survives_the_build_into_the_engine() {
    let (mut p, t) = project("sc-build");
    let key = p.add_track("Key", Uuid::nil());
    let d = p.add_plugin_effect(t, &PluginRef::new("clap", "fake.gain.sc", "Fake Gain SC"));
    p.set_device_sidechain_source(d, 0, key, 1);
    assert_eq!(p.device_sidechain_source(d, 0), key, "the box names it");
    let mut e = Engine::new(Arc::new(Transport::new()));
    let devices =
        build_with_devices(&mut p, &mut e, &opts(), &mut FakeFactory::default()).expect("builds");
    assert!(devices.missing().is_empty(), "{:?}", devices.missing());
    let reader = e
        .tracks()
        .iter()
        .find(|tr| tr.box_id() == t)
        .expect("the reader's track");
    assert_eq!(reader.num_sidechain_slots(), 1, "one feed slot");
    assert_eq!(
        reader.sidechain_source(0),
        key,
        "the feed is wired to the key track"
    );
}

/// A state this build cannot read, and a plug-in of a format no host here opens, leave a stand-in
/// that says why; the box keeps what it held.
#[test]
fn a_damaged_state_or_an_unknown_format_is_a_stand_in_and_the_box_is_left_alone() {
    let (mut p, t) = project("damaged");
    let damaged = p.add_plugin_effect(t, &PluginRef::new("clap", "fake.gain", "Fake Gain"));
    let state = zonus_box::Object::new().with("data", "not base64");
    p.graph_mut().set(damaged, key::PLUGIN_STATE, state.clone());
    let imported = p.add_plugin_effect(t, &PluginRef::new("reaper", "vst2:reaeq", "ReaEQ"));
    let (_, devices) = render_with(&mut p, &mut FakeFactory::default());
    let missing = devices.missing();
    assert_eq!(
        missing.iter().map(|m| m.device_box).collect::<Vec<_>>(),
        [damaged, imported]
    );
    assert!(missing[0].reason.contains("damaged"), "{:?}", missing[0]);
    assert!(missing[1].reason.contains("reaper"), "{:?}", missing[1]);
    let kept = p.graph().get_box(damaged).unwrap().get(key::PLUGIN_STATE);
    assert_eq!(kept, zonus_box::Value::from(state));
}
