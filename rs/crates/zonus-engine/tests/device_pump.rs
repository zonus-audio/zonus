//! The playing devices' main-thread turn (C++: the message loop's timers and callbacks, and
//! `FxParamCapture` hearing a plug-in's own editor): every device gets its turn, what it said comes
//! back by device box, and its editor's moves land on its box -- a gesture as one undo step, in the
//! box's units (normalised for a hosted plug-in), over the baseline it moved from.

use zonus_model::plugin::PluginRef;
use zonus_model::schema;
use zonus_plugin_api::Notification;
use zonus_plugin_api::fake::GAIN;

use crate::devices_fixture;
use devices_fixture::*;

#[test]
fn a_hosted_editors_gesture_lands_on_its_box_as_one_step() {
    let (mut p, t) = project("pump");
    let d = p.add_plugin_effect(t, &PluginRef::new("clap", "fake.scripted", "Scripted"));
    let factory = FakeFactory::default();
    let script = factory.script.clone();
    let mut rig = live_rig(factory);
    rig.handle.rebuild(&mut p).unwrap();
    p.graph_mut().clear_history();

    // Its own editor drags the gain (0..2) from 1 through 1.5 to 0.5, inside one gesture.
    script.notes.borrow_mut().extend([
        Notification::ParamGesture {
            id: GAIN,
            begin: true,
        },
        Notification::ParamValue {
            id: GAIN,
            value: 1.5,
        },
        Notification::ParamValue {
            id: GAIN,
            value: 0.5,
        },
        Notification::ParamGesture {
            id: GAIN,
            begin: false,
        },
        Notification::StateDirty,
    ]);
    let notes = rig.handle.pump_devices(&mut p);
    assert_eq!(script.turns.get(), 1, "its main-thread turn");
    assert_eq!(notes.len(), 5, "everything it said, for the app: {notes:?}");
    assert!(notes.iter().all(|(b, _)| *b == d), "by its box");

    let k = schema::param_key("gain");
    let gain =
        |p: &zonus_model::project::Project| p.graph().get_box(d).unwrap().get(&k).to_double();
    assert_eq!(
        gain(&p),
        0.25,
        "0.5 of 0..2, normalised as a hosted box keeps it"
    );
    p.undo();
    assert_eq!(
        gain(&p),
        0.5,
        "one step for the drag, back to the 1.0 it moved from"
    );
    assert!(rig.handle.pump_devices(&mut p).is_empty(), "nothing new");
    assert_eq!(script.turns.get(), 2, "but a turn on every pump");
}

#[test]
fn a_restart_reactivates_only_the_requesting_device_and_rebuilds_its_graph() {
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::time::Duration;

    let (mut project, track) = project("restart-device");
    let device =
        project.add_plugin_effect(track, &PluginRef::new("clap", "fake.scripted", "Scripted"));
    project.add_plugin_effect(track, &PluginRef::new("clap", "fake.ring", "Ring"));
    let factory = FakeFactory::default();
    let script = factory.script.clone();
    let ring_activations = factory.ring_activations.clone();
    let mut rig = live_rig(factory);
    rig.handle.rebuild(&mut project).unwrap();
    rig.play(1);
    let initial_instance = rig.made_in(device);
    assert_eq!(script.activations.get(), 1);
    let backend = rig.backend.clone();
    let dev = rig.dev.clone();
    let done = AtomicBool::new(false);
    std::thread::scope(|scope| {
        let done = &done;
        scope.spawn(move || {
            while !done.load(Ordering::Acquire) {
                backend.pump(&dev, 1);
                std::thread::sleep(Duration::from_millis(1));
            }
        });
        let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            for latency in [27, 0] {
                let prior_generation = rig.handle.devices_mut().unwrap().generation();
                script.next_latency.set(latency);
                script
                    .notes
                    .borrow_mut()
                    .push(Notification::RestartRequested);
                assert_eq!(
                    rig.handle.pump_devices(&mut project),
                    [(device, Notification::RestartRequested)]
                );
                let mut set = rig.handle.devices_mut().unwrap();
                assert!(set.generation() > prior_generation);
                let instance = set.get_mut(device).unwrap();
                assert_eq!(Some(instance.made_in()), initial_instance);
                assert_eq!(instance.instance_mut().unwrap().latency_frames(), latency);
            }
        }));
        done.store(true, Ordering::Release);
        if let Err(panic) = result {
            std::panic::resume_unwind(panic);
        }
    });
    assert_eq!(script.activations.get(), 3);
    assert_eq!(ring_activations.load(Ordering::Relaxed), 1);
}
