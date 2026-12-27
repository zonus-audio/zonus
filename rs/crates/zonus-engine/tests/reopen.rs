//! The running engine moved to another stream (C++ `AudioEngine::applyDeviceSetup`): another
//! device, another buffer size, another rate -- the same engine, its project rebuilt for the new
//! stream, the transport's place kept in seconds, and the old stream's callback silent.

use std::sync::Arc;

use zonus_engine::engine::Engine;
use zonus_engine::live_callback::split;
use zonus_engine::transport::Transport;
use zonus_io_api::fake::{FakeAudioBackend, FakeDevice};
use zonus_io_api::{AudioBackend, AudioCallback, AudioStream, StreamConfig};

use crate::devices_fixture::{FakeFactory, project};

fn config(rate: u32, frames: u32) -> StreamConfig {
    StreamConfig {
        sample_rate: rate,
        buffer_frames: frames,
        input_channels: vec![],
        output_channels: vec![0, 1],
    }
}

fn sounds(out: &[f32]) -> bool {
    out.iter().any(|s| s.abs() > 0.1)
}

#[test]
fn the_engine_moves_to_another_device_rate_and_block_and_plays_on() {
    let a = FakeDevice::interface("a", 0, 2);
    let b = FakeDevice::interface("b", 0, 2);
    let (da, db) = (a.info.id.clone(), b.info.id.clone());
    let backend = FakeAudioBackend::new(vec![a, b]);
    let (cb, mut handle) = split(Engine::new(Arc::new(Transport::new())));
    handle.set_device_factory(Some(Box::new(FakeFactory::default())));
    let mut stream: Option<Box<dyn AudioStream>> = Some(
        backend
            .open(&da, &config(48000, 512), Box::new(cb))
            .unwrap(),
    );
    stream.as_mut().unwrap().start().unwrap();

    let (mut p, _) = project("reopen");
    handle.rebuild(&mut p).unwrap();
    handle.transport().play();
    backend.pump(&da, 4);
    handle.collect();
    assert!(
        sounds(&backend.take_output(&da, 0)),
        "plays on the first device"
    );
    let at = handle.transport().position();
    let transport = Arc::clone(handle.transport());

    // Another device, another rate, another block.
    let active = handle
        .reopen(&mut stream, &backend, &db, &config(96000, 256))
        .unwrap();
    assert_eq!((active.sample_rate, active.max_frames), (96000, 256));
    assert_eq!(
        (handle.shape().sample_rate(), handle.shape().max_frames()),
        (96000.0, 256),
        "the engine prepared for the new stream"
    );
    assert!(
        Arc::ptr_eq(&transport, handle.transport()),
        "the same engine, its transport kept"
    );
    assert_eq!(
        handle.transport().position(),
        at * 2,
        "its place kept in seconds: twice the samples at twice the rate"
    );
    handle.rebuild(&mut p).unwrap();
    backend.pump(&db, 8);
    handle.collect();
    assert_eq!(
        handle.shape().refused_stages(),
        0,
        "the rebuild was made for the new stream"
    );
    assert!(
        sounds(&backend.take_output(&db, 0)),
        "and plays on the second"
    );
    assert!(
        handle.transport().is_playing(),
        "the transport did not stop for it"
    );
}

#[test]
fn a_replaced_callback_is_silent() {
    let (mut old, mut handle) = split(Engine::new(Arc::new(Transport::new())));
    let _new = handle.stream_callback();
    let dev = FakeDevice::interface("x", 0, 2);
    let id = dev.info.id.clone();
    let backend = FakeAudioBackend::new(vec![dev]);
    // The replaced callback handed to a stream does nothing, and never reaches the engine.
    old.prepare(
        &backend
            .open(&id, &config(48000, 512), Box::new(handle.stream_callback()))
            .unwrap()
            .config(),
    );
    assert_eq!(
        handle.shape().prepares(),
        1,
        "only the new callback prepared it"
    );
}

/// The status bar's CPU read-out (C++ `getCpuUsage`): the callback's own time over its blocks',
/// smoothed -- above zero once blocks have played, never past one, and back to zero for a new
/// stream.
#[test]
fn the_callbacks_cpu_load_is_measured_and_starts_again_with_a_stream() {
    let dev = FakeDevice::interface("cpu", 0, 2);
    let id = dev.info.id.clone();
    let backend = FakeAudioBackend::new(vec![dev]);
    let (cb, mut handle) = split(Engine::new(Arc::new(Transport::new())));
    let mut stream: Option<Box<dyn AudioStream>> = Some(
        backend
            .open(&id, &config(48000, 256), Box::new(cb))
            .unwrap(),
    );
    stream.as_mut().unwrap().start().unwrap();
    assert_eq!(handle.cpu_load(), 0.0, "nothing played yet");
    backend.pump(&id, 20);
    let load = handle.cpu_load();
    assert!(load > 0.0 && load <= 1.0, "measured: {load}");
    handle
        .reopen(&mut stream, &backend, &id, &config(48000, 512))
        .unwrap();
    assert_eq!(handle.cpu_load(), 0.0, "a new stream starts again");
}
