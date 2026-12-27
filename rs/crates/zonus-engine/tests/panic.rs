//! Panic (C++ `AudioEngine::panic`): the transport and the audition stop, and the audio thread
//! puts every chain's tails back to silence -- here a device's delay line, which otherwise plays
//! what it held into the next start.

use zonus_engine::rt_guard::thread_violations;
use zonus_model::plugin::PluginRef;

use crate::devices_fixture;
use devices_fixture::*;

/// Plays the fixture's 0.5 DC clip through a delaying device, then starts again past the clip's
/// end, with or without a panic between; the first block of that second start.
fn restart_past_the_clip(panic: bool) -> (Vec<f32>, bool) {
    let (mut p, t) = project(if panic { "panic" } else { "panic-control" });
    p.add_plugin_effect(t, &PluginRef::new("clap", "fake.gain.lat", "Delay"));
    let mut rig = live_rig(FakeFactory::default());
    rig.handle.rebuild(&mut p).unwrap();
    rig.handle.transport().play();
    rig.play(4);
    if panic {
        rig.handle.panic().unwrap();
    } else {
        rig.handle.transport().stop();
    }
    let stopped = !rig.handle.transport().is_playing();
    rig.handle.transport().set_position(2 * LEN as i64);
    rig.handle.transport().play();
    (rig.play(1), stopped)
}

#[test]
fn a_panic_stops_and_clears_every_chains_tail() {
    let (control, _) = restart_past_the_clip(false);
    let tail = control.iter().fold(0.0f32, |m, v| m.max(v.abs()));
    assert!(
        tail > 0.1,
        "without a panic the delay line plays what it held: peak {tail}"
    );
    let (after, stopped) = restart_past_the_clip(true);
    let peak = after.iter().fold(0.0f32, |m, v| m.max(v.abs()));
    assert!(stopped, "the panic stops the transport");
    assert!(peak < 1e-6, "after a panic, silence: peak {peak}");
}

#[test]
fn a_panic_allocates_nothing_on_the_audio_thread() {
    let (mut p, t) = project("panic-alloc");
    p.add_plugin_effect(t, &PluginRef::new("clap", "fake.gain.lat", "Delay"));
    let mut rig = live_rig(FakeFactory::default());
    rig.handle.rebuild(&mut p).unwrap();
    rig.handle.transport().play();
    rig.play(2);
    rig.handle.panic().unwrap();
    rig.handle.transport().play();
    let before = thread_violations();
    rig.play(2);
    assert_eq!(
        thread_violations() - before,
        0,
        "the audio thread allocated"
    );
}

/// What stopping does to the FX tails (C++ `setFxTailsAfterStop`, on by default): with tails on
/// the chains keep running after a stop, so a delay line plays out what it held; off, the chains
/// stop with the transport and the tail is cut. Measured past the de-clicker's 4 ms stop ramp and
/// inside the delay's half block.
#[test]
fn after_a_stop_the_tails_ring_out_unless_switched_off() {
    let peak_after_stop = |tails: Option<bool>| {
        let (mut p, t) = project("tails");
        p.add_plugin_effect(t, &PluginRef::new("clap", "fake.gain.lat", "Delay"));
        let mut rig = live_rig(FakeFactory::default());
        if let Some(on) = tails {
            rig.handle.settings().set_fx_tails(on);
        }
        rig.handle.rebuild(&mut p).unwrap();
        rig.handle.transport().play();
        rig.play(4);
        rig.handle.transport().stop();
        rig.play(1)[200..250]
            .iter()
            .fold(0.0f32, |m, v| m.max(v.abs()))
    };
    let (default, on, off) = (
        peak_after_stop(None),
        peak_after_stop(Some(true)),
        peak_after_stop(Some(false)),
    );
    assert!(on > 0.1, "on: the delay line plays out ({on})");
    assert_eq!(default, on, "and on is the default, as in C++");
    assert!(off < 1e-6, "off: cut at the stop ({off})");
}

/// A device whose `reset` does nothing (the Zonus devices', a VST3's, an LV2's, a JSFX's): it
/// rang on after a panic (the person's report, 2026-10-26). The panic deactivates and activates
/// every device while the callback runs, so it starts again silent, the device still in its chain.
#[test]
fn a_panic_silences_a_device_whose_reset_does_not() {
    let (mut p, t) = project("panic-ring");
    p.add_plugin_effect(t, &PluginRef::new("clap", "fake.ring", "Ring"));
    let factory = FakeFactory::default();
    let activations = std::sync::Arc::clone(&factory.ring_activations);
    let mut rig = live_rig(factory);
    rig.handle.rebuild(&mut p).unwrap();
    rig.handle.transport().play();
    let rang = rig.play(4);
    assert!(
        rang[BLOCK..].iter().all(|v| (*v - ring::RING).abs() < 1e-6),
        "it rings"
    );
    assert_eq!(activations.load(std::sync::atomic::Ordering::SeqCst), 1);

    // The device's callback keeps running while the panic waits for it, as a sound card's does.
    let (backend, dev) = (rig.backend.clone(), rig.dev.clone());
    let done = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
    let pumping = {
        let done = std::sync::Arc::clone(&done);
        std::thread::spawn(move || {
            while !done.load(std::sync::atomic::Ordering::SeqCst) {
                backend.pump(&dev, 1);
                std::thread::sleep(std::time::Duration::from_millis(1));
            }
        })
    };
    rig.handle.panic().unwrap();
    done.store(true, std::sync::atomic::Ordering::SeqCst);
    pumping.join().unwrap();
    assert_eq!(
        activations.load(std::sync::atomic::Ordering::SeqCst),
        2,
        "the panic activated it again"
    );

    // Past the clip, so nothing new reaches it: a ringing device would still ring.
    let _ = rig.backend.take_output(&rig.dev, 0);
    rig.handle.transport().set_position(2 * LEN as i64);
    rig.handle.transport().play();
    let after = rig.play(2);
    let peak = after.iter().fold(0.0f32, |m, v| m.max(v.abs()));
    assert!(peak < 1e-6, "after a panic, silence: peak {peak}");
    assert_eq!(
        rig.handle.devices_mut().map(|d| d.missing().len()),
        Some(0),
        "and the device is still there"
    );
}
