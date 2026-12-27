//! The performance panel's figures, on the fake device:
//! a device that takes a known time reads back as that time, for itself and for its track; a chain
//! of them is the block's critical path; the threads that took part are counted; and nothing is
//! timed while the panel is closed.

use std::sync::Arc;
use std::time::Duration;

use zonus_box::Uuid;
use zonus_engine::audio_clip::AudioClip;
use zonus_engine::engine::Engine;
use zonus_engine::fx_graph::{FxDevice, FxDeviceInfo};
use zonus_engine::live_callback::split;
use zonus_engine::perf::{PerfSnapshot, RealtimeState};
use zonus_engine::track::Track;
use zonus_engine::transport::Transport;
use zonus_io_api::fake::{FakeAudioBackend, FakeDevice};
use zonus_io_api::{AudioBackend, StreamConfig};
use zonus_plugin_api::{
    AudioPort, AudioPortLayout, NotePorts, PluginProcessor, ProcessIo, ProcessStatus,
};

const SR: u32 = 48000;
const BLOCK: usize = 512;
const BLOCKS: usize = 40;
/// What the slow device takes per call.
const SPIN: Duration = Duration::from_micros(400);

fn id(n: u128) -> Uuid {
    Uuid::from_u128(n)
}

/// Passes its input, taking `SPIN` per call.
struct Slow;
impl PluginProcessor for Slow {
    fn process(&mut self, io: &mut ProcessIo<'_>) -> ProcessStatus {
        let until = std::time::Instant::now() + SPIN;
        while std::time::Instant::now() < until {
            std::hint::spin_loop();
        }
        for ch in 0..io.outputs[0].channels.len() {
            let src = &io.inputs[0].channels[ch][..io.frames];
            io.outputs[0].channels[ch][..io.frames].copy_from_slice(src);
        }
        ProcessStatus::Continue
    }
    fn reset(&mut self) {}
}

fn slow(name: &str) -> FxDevice {
    let port = AudioPort {
        name: "p".into(),
        channels: 2,
        main: true,
        sidechain: false,
    };
    FxDevice {
        processor: Box::new(Slow),
        info: FxDeviceInfo {
            name: name.into(),
            ports: AudioPortLayout {
                inputs: vec![port.clone()],
                outputs: vec![port],
            },
            note_ports: NotePorts::default(),
            latency: 0,
            missing: false,
        },
    }
}

fn tone(n: u128) -> Track {
    let mut t = Track::new(n as i32, format!("T{n}"));
    t.set_box_id(id(n));
    let a = vec![0.1f32; BLOCKS * BLOCK * 2];
    t.add_clip(AudioClip::from_channels("dc", vec![a.clone(), a], 0));
    t
}

/// The master, a track with two slow devices in series, and two plain tracks.
fn tracks() -> Vec<Track> {
    let mut m = Track::new(0, "Master");
    m.set_master(true);
    m.set_box_id(id(100));
    let mut heavy = tone(1);
    heavy.add_effect(slow("Slow A"), id(11));
    heavy.add_effect(slow("Slow B"), id(12));
    vec![m, heavy, tone(2), tone(3)]
}

/// The figures of `BLOCKS` blocks played on `threads` threads, the panel open or not.
fn measured(threads: usize, open: bool) -> PerfSnapshot {
    measured_with(tracks(), threads, open).0
}

/// [`measured`] over `tracks`, with what the device played.
fn measured_with(tracks: Vec<Track>, threads: usize, open: bool) -> (PerfSnapshot, Vec<f32>) {
    let device = FakeDevice::interface("fake", 2, 2);
    let dev = device.info.id.clone();
    let backend = FakeAudioBackend::new(vec![device]);
    let mut engine = Engine::new(Arc::new(Transport::new()));
    engine.prepare(f64::from(SR), BLOCK);
    engine.set_tracks(tracks);
    let (cb, mut handle) = split(engine);
    let config = StreamConfig {
        sample_rate: SR,
        buffer_frames: BLOCK as u32,
        input_channels: vec![],
        output_channels: vec![0, 1],
    };
    let mut stream = backend.open(&dev, &config, Box::new(cb)).expect("opens");
    stream.start().expect("starts");
    let setup = handle.realtime_setup(stream.realtime_context());
    handle.set_render_threads(threads, Some(setup)).unwrap();
    handle.live().perf().set_enabled(open);
    handle.transport().play();
    backend.pump(&dev, 2); // the pool handed over, the first blocks out of the way
    let _ = handle.live().perf().snapshot();
    let _ = backend.take_output(&dev, 0);
    backend.pump(&dev, BLOCKS);
    let s = handle.live().perf().snapshot();
    let out = backend.take_output(&dev, 0);
    handle.set_render_threads(1, None).unwrap();
    backend.pump(&dev, 1);
    handle.collect();
    (s, out)
}

fn ms(ns: u64) -> f64 {
    ns as f64 / 1.0e6
}

#[test]
fn a_slow_device_reads_back_as_its_time_for_itself_and_its_track() {
    let s = measured(4, true);
    let spin = SPIN.as_nanos() as u64;
    let heavy = s
        .tracks
        .iter()
        .find(|t| t.box_id == id(1))
        .expect("the heavy track is measured");
    let devices: Vec<_> = heavy
        .devices
        .iter()
        .map(|d| (d.name.as_str(), d.process.count, ms(d.process.average_ns())))
        .collect();
    println!(
        "heavy track: task {:.3} ms average over {}; devices {devices:?}; critical {:.3} ms, work {:.3} ms, deadline {:.3} ms",
        ms(heavy.task.average_ns()),
        heavy.task.count,
        ms(s.critical.average_ns()),
        ms(s.work.average_ns()),
        ms(s.deadline_ns)
    );
    assert_eq!(heavy.task.count, BLOCKS as u64, "one task a block");
    for d in &heavy.devices {
        assert_eq!(
            d.process.count, BLOCKS as u64,
            "{}: one call a block",
            d.name
        );
        let avg = d.process.average_ns();
        assert!(
            avg >= spin && avg < spin * 2,
            "{}: {avg} ns a call for a {spin} ns spin",
            d.name
        );
    }
    let task = heavy.task.average_ns();
    assert!(
        task >= 2 * spin && task < 4 * spin,
        "the track holds both devices: {task} ns"
    );
    assert!(
        s.critical.average_ns() >= task,
        "the heavy track is the critical path: {} ns against its task's {task}",
        s.critical.average_ns()
    );
    assert!(
        s.work.average_ns() >= s.critical.average_ns(),
        "work is at least the critical path"
    );
    assert_eq!(s.threads.len(), 4, "the device's thread and three workers");
    let tasks: u64 = s.threads.iter().map(|t| t.tasks).sum();
    assert_eq!(
        tasks,
        3 * BLOCKS as u64,
        "every task counted once, on some thread"
    );
    assert!(
        s.threads[1..]
            .iter()
            .all(|t| t.realtime == RealtimeState::Joined),
        "the workers joined the fake stream's context: {:?}",
        s.threads.iter().map(|t| t.realtime).collect::<Vec<_>>()
    );
    assert_eq!(
        s.block.count, BLOCKS as u64,
        "every block against its deadline"
    );
    assert_eq!(
        s.deadline_ns,
        (BLOCK as f64 * 1.0e9 / f64::from(SR)) as u64,
        "the deadline is the block's length"
    );
}

#[test]
fn nothing_but_the_block_is_timed_while_the_panel_is_closed() {
    let s = measured(2, false);
    assert_eq!(s.block.count, BLOCKS as u64, "the block always");
    assert!(
        s.tracks
            .iter()
            .all(|t| t.task.count == 0 && t.devices.iter().all(|d| d.process.count == 0)),
        "no task or device timed"
    );
    assert_eq!(
        (
            s.critical.count,
            s.threads.iter().map(|t| t.tasks).sum::<u64>()
        ),
        (0, 0),
        "nor the threads"
    );
}

#[test]
fn the_engines_memory_is_its_stages_buffers_and_the_process_is_read_from_the_system() {
    let mut engine = Engine::new(Arc::new(Transport::new()));
    engine.prepare(f64::from(SR), BLOCK);
    let (_cb, mut handle) = split(engine);
    assert_eq!(handle.memory_facts().engine_bytes, 0, "no stage yet");
    handle.set_tracks(tracks()).expect("handed over");
    let m = handle.memory_facts();
    // Four tracks' two buffers of BLOCK stereo f32 are 64 KiB alone; the event lists more.
    let floor = 4 * 2 * (2 * BLOCK * 4) as u64;
    println!("engine {} bytes, media {:?}", m.engine_bytes, m.media);
    assert!(
        m.engine_bytes >= floor,
        "{} bytes, at least {floor}",
        m.engine_bytes
    );
    let p = zonus_engine::perf::process_memory().expect("the system says");
    assert!(
        p.footprint > 0 && p.resident > 0 && p.peak >= p.footprint / 2,
        "{p:?}"
    );
}

/// The master, a track whose two slow devices are parallel branches, and two plain tracks.
fn branching() -> Vec<Track> {
    let mut v = tracks();
    let heavy = &mut v[1];
    heavy
        .fx_tree_graph_mut(0)
        .expect("the default tree")
        .move_parallel(1, 0);
    v
}

#[test]
fn a_chains_parallel_branches_run_on_two_threads_and_sound_the_same() {
    let spin = SPIN.as_nanos() as u64;
    let (one, out_one) = measured_with(branching(), 1, true);
    let (four, out_four) = measured_with(branching(), 4, true);
    let task = |s: &PerfSnapshot| {
        s.tracks
            .iter()
            .find(|t| t.box_id == id(1))
            .unwrap()
            .task
            .average_ns()
    };
    println!(
        "the branching track: {:.3} ms on one thread, {:.3} ms on four",
        ms(task(&one)),
        ms(task(&four))
    );
    assert!(
        task(&one) >= 2 * spin,
        "one thread runs both branches: {}",
        task(&one)
    );
    // The time is printed, not judged: on a machine running other tests beside it a thread's
    // speed is the scheduler's. What is judged is that another thread ran a branch.
    let shared: u64 = four.threads.iter().map(|t| t.shared_steps).sum();
    assert!(
        shared > 0,
        "another thread ran steps of the chain: {:?}",
        four.threads
            .iter()
            .map(|t| t.shared_steps)
            .collect::<Vec<_>>()
    );
    assert_eq!(
        one.threads.iter().map(|t| t.shared_steps).sum::<u64>(),
        0,
        "one thread shares nothing"
    );
    let at = out_one
        .iter()
        .zip(&out_four)
        .position(|(a, b)| a.to_bits() != b.to_bits());
    assert_eq!(
        at,
        None,
        "the same samples, bit for bit ({} each)",
        out_one.len()
    );
    assert!(
        !out_one.is_empty() && out_one.iter().any(|v| *v != 0.0),
        "it plays"
    );
}
