//! The live path against the offline one: a corpus project opened as the app opens it, the engine split
//! onto a fake device's stream, the tracks handed over with `EngineHandle::rebuild`, and the transport
//! played. What reaches the device's outputs is the project's own bounce, sample for sample, once the
//! de-clicker's fade-in after play has passed.

use std::sync::Arc;

use zonus_engine::declicker::OutputDeclicker;
use zonus_engine::engine::Engine;
use zonus_engine::live_callback::split;
use zonus_engine::transport::Transport;
use zonus_io_api::fake::{FakeAudioBackend, FakeDevice};
use zonus_io_api::{AudioBackend, StreamConfig};

use crate::render::BLOCK;

const OUTPUTS: u32 = 16;

/// Plays `name` live and returns the worst difference from its bounce, after the fade.
fn play(root: &std::path::Path, name: &str) -> Result<f32, String> {
    let input = root.join("2026-10-19").join(format!("{name}.zproj"));
    let bounce = std::env::temp_dir().join(format!("zonus-live-{name}-{}.wav", std::process::id()));
    crate::render::render_project(&input, &bounce)?;
    let offline = crate::wav::parse(&std::fs::read(&bounce).map_err(|e| e.to_string())?)?;
    let _ = std::fs::remove_file(bounce);
    let (mut project, rate, working) = crate::render::open_project(&input)?;

    let device = FakeDevice::interface("fake", 0, OUTPUTS as usize);
    let dev = device.info.id.clone();
    let backend = FakeAudioBackend::new(vec![device]);
    let (cb, mut handle) = split(Engine::new(Arc::new(Transport::new())));
    let config = StreamConfig {
        sample_rate: rate as u32,
        buffer_frames: BLOCK as u32,
        input_channels: vec![],
        output_channels: (0..OUTPUTS).collect(),
    };
    let mut stream = backend
        .open(&dev, &config, Box::new(cb))
        .map_err(|e| e.to_string())?;
    stream.start().map_err(|e| e.to_string())?;
    handle.set_device_factory(Some(crate::render::device_factory(&[])?));
    handle.rebuild(&mut project)?;
    handle.transport().play();

    let frames = offline.samples.len() / offline.channels;
    backend.pump(&dev, frames.div_ceil(BLOCK));
    let outs: Vec<Vec<f32>> = (0..offline.channels)
        .map(|ch| backend.take_output(&dev, ch))
        .collect();
    // The stream (and the tracks on it) before the handle and the devices it holds.
    drop(stream);
    handle.collect();
    if let Some(dir) = working {
        let _ = std::fs::remove_dir_all(dir);
    }

    let fade = (OutputDeclicker::FADE_MS * 0.001 * rate).round() as usize;
    let mut worst = 0.0f32;
    for i in fade..frames {
        for (ch, out) in outs.iter().enumerate() {
            worst = worst.max((out[i] - offline.samples[i * offline.channels + ch]).abs());
        }
    }
    Ok(worst)
}

/// `stretch-warp` is left out: live, a committed stretch renders at the project's quality, not the
/// final quality a bounce asks for, so it is a different render by design.
#[test]
fn live_playback_on_the_fake_device_is_the_bounce() {
    let Some(root) = crate::session::oracle_root() else {
        println!("SKIPPED: no oracle corpus");
        return;
    };
    crate::render::require_device_bundle();
    let _one_main_thread = (crate::render::BUNDLE_LOCK.lock()).unwrap_or_else(|e| e.into_inner());
    let failures: Vec<_> = [
        "audio-plain",
        "audio-plain-44k",
        "comps",
        "multichannel",
        "midi-instrument",
        "tempo-meter",
        "routing",
        "automation",
        "fx-chains",
    ]
    .into_iter()
    .filter_map(|name| match play(&root, name) {
        Ok(0.0) => None,
        other => Some(format!("{name}: {other:?}")),
    })
    .collect();
    assert!(failures.is_empty(), "{failures:#?}");
}
