//! Deterministic inputs through every device, compared with recorded renders.

use std::path::Path;
use zonus_device_sdk::plugin_id;
use zonus_device_testkit::null::{BLOCK, RATE, noise};
use zonus_device_testkit::{Input, Library, NoteEvent};

const BLOCKS: usize = 96;
const PROBE_SPACING: usize = 31;
const TOLERANCE: f32 = 3e-5;

fn render(lib: &Library, device: &str) -> Vec<f32> {
    let mut plugin = lib.create(&plugin_id(device)).unwrap();
    assert!(plugin.configure_main(2), "{device}: stereo layout");
    let sidechain_count = plugin.audio_ports(true).len().saturating_sub(1);
    plugin.set_tempo(121.0);
    plugin.set_transport(0.0, true);
    plugin.activate(RATE, BLOCK as u32);
    // The Doubler's modulated wet path is seeded from the clock.
    if device == "doubler" {
        let effect = plugin
            .params()
            .into_iter()
            .find(|param| param.key.as_deref() == Some("effect"))
            .unwrap();
        plugin.set_values(&[(effect.id, 0.0)]);
    }
    let note_on = NoteEvent {
        time: 23,
        key: 57,
        on: true,
        velocity: 0.75,
    };
    let note_off = NoteEvent {
        time: 53,
        on: false,
        ..note_on
    };
    let mut reference = Vec::new();
    for block in 0..BLOCKS {
        let signal = |channel: usize| {
            let gain = if block % 24 < 16 { 0.17 } else { 0.0 };
            // Keep the pitch tracker on a voiced input rather than near its noise gate.
            if device == "harmoniser" {
                return (0..BLOCK)
                    .map(|frame| {
                        let time = (block * BLOCK + frame) as f64 / RATE;
                        let phase = std::f64::consts::TAU * 110.0 * time;
                        gain * (phase.sin() + 0.3 * (2.0 * phase).sin()) as f32
                    })
                    .collect();
            }
            noise((block * 127 + channel + 1) as u64, BLOCK)
                .into_iter()
                .map(|sample| gain * sample)
                .collect::<Vec<_>>()
        };
        let main = [signal(0), signal(1)];
        let sidechains: Vec<_> = (0..sidechain_count)
            .map(|index| vec![signal(2 * index + 2), signal(2 * index + 3)])
            .collect();
        let notes = if plugin.note_ports(true) == 0 {
            &[][..]
        } else {
            match block {
                1 => std::slice::from_ref(&note_on),
                64 => std::slice::from_ref(&note_off),
                _ => &[],
            }
        };
        let output = plugin.run(&Input {
            main: &main,
            sidechains: &sidechains,
            params: &[],
            notes,
            midi: &[],
        });
        for channel in output.main {
            assert!(channel.iter().all(|sample| sample.is_finite()), "{device}");
            let rms = (channel.iter().map(|sample| sample * sample).sum::<f32>()
                / channel.len() as f32)
                .sqrt();
            reference.push(rms);
            reference.extend(
                channel
                    .into_iter()
                    .skip(block % PROBE_SPACING)
                    .step_by(PROBE_SPACING),
            );
        }
    }
    reference
}

#[test]
fn the_native_devices_match_synthetic_reference_renders() {
    // Capture explicitly from the combined bundle, never from the bundle under test.
    let capture = std::env::var_os("ZONUS_CAPTURE_REFERENCE_BUNDLE");
    let lib = match &capture {
        Some(path) => {
            let lib = Library::open(Path::new(path)).unwrap();
            assert!(lib.plugin_ids().len() >= 50);
            lib
        }
        None => crate::bundles::rust_bundle(),
    };
    let folder = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/data/package-split/renders");
    let mut differences = Vec::new();
    for def in zonus_devices::DEVICES {
        let actual = render(&lib, def.id);
        // These four renders drift beyond the shared tolerance on baseline
        // x86_64 without FMA (Linux, and Windows, which matches the same renders).
        // The cab's was made on arm64 with `zonus_dsp::contract` unfused, which gives the
        // amp's and the plex delay's recorded ones to 5e-6. The harmoniser's was made by an x86_64
        // build on macOS: a splice after the input stops differs for a millisecond, by 0.002 at most.
        // Linux makes that splice as the x86_64 render does and Windows as the shared one, so the
        // harmoniser may match either.
        let mut path = folder.clone();
        if cfg!(all(
            any(target_os = "linux", target_os = "windows"),
            target_arch = "x86_64",
            not(target_feature = "fma")
        )) && matches!(def.id, "plexdelay" | "amp" | "cab" | "harmoniser")
        {
            path.push("linux-x86_64-no-fma");
        }
        path.push(format!("{}.f32le", def.id));
        if capture.is_some() {
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            let bytes: Vec<_> = actual
                .iter()
                .flat_map(|sample| sample.to_le_bytes())
                .collect();
            std::fs::write(path, bytes).unwrap();
            continue;
        }
        let error_against = |path: &Path| {
            let bytes = std::fs::read(path).unwrap();
            assert_eq!(bytes.len(), actual.len() * 4, "{}", def.id);
            actual
                .iter()
                .zip(bytes.chunks_exact(4))
                .map(|(actual, bytes)| {
                    (actual - f32::from_le_bytes(bytes.try_into().unwrap())).abs()
                })
                .fold(0.0, f32::max)
        };
        let mut error = error_against(&path);
        if def.id == "harmoniser" {
            error = error.min(error_against(&folder.join("harmoniser.f32le")));
        }
        if error > TOLERANCE {
            differences.push(format!("{}: render error {error:e}", def.id));
        }
    }
    assert!(differences.is_empty(), "{}", differences.join("\n"));
}
