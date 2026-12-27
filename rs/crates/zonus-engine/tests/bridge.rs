//! The multi-clock bridge and latency calibration, with the allocation guard installed: the ring,
//! the drift controller, the chirp's correlation (`Tests_LatencyCalibrator`), the engine's
//! measurement on the fake device's loopback, and satellite inputs and outputs on their own clocks.

use std::sync::Arc;

use zonus_box::Uuid;
use zonus_engine::audio_clip::AudioClip;
use zonus_engine::audio_ring::audio_ring;
use zonus_engine::drift::DriftController;
use zonus_engine::engine::Engine;
use zonus_engine::latency_calibrator::LatencyCalibrator;
use zonus_engine::live_callback::{EngineHandle, split};
use zonus_engine::rt_guard::thread_violations as violations;
use zonus_engine::track::Track;
use zonus_engine::transport::Transport;
use zonus_io_api::fake::{FakeAudioBackend, FakeDevice, InputSignal};
use zonus_io_api::{AudioBackend, AudioStream, DeviceId, StreamConfig};

fn id(n: u128) -> Uuid {
    Uuid::from_u128(n)
}

fn master() -> Track {
    let mut m = Track::new(0, "Master");
    m.set_master(true);
    m.set_box_id(id(100));
    m
}

/// A small deterministic noise source (xorshift), uniform in `-amp..amp`.
struct Noise(u32);
impl Noise {
    fn next(&mut self, amp: f32) -> f32 {
        let mut x = self.0;
        x ^= x << 13;
        x ^= x >> 17;
        x ^= x << 5;
        self.0 = x;
        (x as f32 / u32::MAX as f32 * 2.0 - 1.0) * amp
    }
}

#[test]
fn the_ring_wraps_and_says_when_it_is_full_or_empty() {
    let (mut w, mut r) = audio_ring(2, 8);
    let a = [1.0, 2.0, 3.0, 4.0, 5.0, 6.0];
    assert_eq!(w.write(&[&a, &a], 6), 6);
    let (mut x, mut y) = ([0.0f32; 6], [0.0f32; 6]);
    assert_eq!(r.read(&mut [&mut x[..4], &mut y[..4]], 4), 4);
    assert_eq!(&x[..4], &[1.0, 2.0, 3.0, 4.0]);
    assert_eq!(
        w.write(&[&a], 6),
        6,
        "across the end; a missing channel is written as silence"
    );
    assert_eq!(w.write(&[&a, &a], 6), 0, "full: nothing more");
    assert_eq!((r.ready(), w.free()), (8, 0));
    assert_eq!(r.read(&mut [&mut x[..], &mut y[..]], 6), 6);
    assert_eq!(
        (x, y),
        (
            [5.0, 6.0, 1.0, 2.0, 3.0, 4.0],
            [5.0, 6.0, 0.0, 0.0, 0.0, 0.0]
        )
    );
    assert_eq!(
        r.read(&mut [&mut x[..]], 6),
        2,
        "an underrun reads what there is"
    );
}

#[test]
fn the_drift_controller_settles_on_the_true_ratio() {
    // The producer runs 100 ppm fast; the consumer reads a nominal block times the ratio.
    let (block, target) = (512.0f64, 1024usize);
    let mut d = DriftController::new(target);
    let (mut fill, mut made, mut taken) = (target as f64, 0.0f64, 0.0f64);
    for _ in 0..200_000 {
        made += block * 1.0001;
        let ratio = d.update(fill.round() as usize);
        let want = block * ratio;
        taken += want;
        fill = target as f64 + made - taken;
    }
    assert!((d.ratio() - 1.0001).abs() < 2.0e-6, "ratio {}", d.ratio());
    assert!(
        (fill - target as f64).abs() < target as f64 * 0.05,
        "fill {fill}"
    );
}

#[test]
fn the_chirp_is_found_where_it_was_planted() {
    let cal = LatencyCalibrator::new(48000.0, 4096);
    let m = cal.reference().len();
    assert_eq!(m, 4096);
    let plant = |delay: usize, scale: f32, noise: f32, seed: u32| {
        let mut x = vec![0.0f32; delay + m + 2000];
        for (i, v) in cal.reference().iter().enumerate() {
            x[delay + i] = scale * v;
        }
        let mut rng = Noise(seed);
        if noise > 0.0 {
            x.iter_mut().for_each(|v| *v += rng.next(noise));
        }
        x
    };
    let r = cal.estimate(&plant(1234, 1.0, 0.0, 1), 8000, 0.30);
    assert!(
        r.ok() && r.latency_samples == 1234 && r.confidence > 0.9,
        "clean: {r:?}"
    );
    let r = cal.estimate(&plant(512, 0.15, 0.0, 2), 8000, 0.30);
    assert!(
        r.ok() && (r.latency_samples - 512).abs() <= 1,
        "attenuated: {r:?}"
    );
    let r = cal.estimate(&plant(3000, 0.5, 0.05, 3), 8000, 0.30);
    assert!(
        r.ok() && (r.latency_samples - 3000).abs() <= 2,
        "under noise: {r:?}"
    );
    let mut rng = Noise(4);
    let noise: Vec<f32> = (0..16000).map(|_| rng.next(0.2)).collect();
    assert!(
        !cal.estimate(&noise, 8000, 0.30).ok(),
        "pure noise: no false match"
    );
    assert!(
        !cal.estimate(&[0.1; 100], 8000, 0.30).ok(),
        "shorter than the chirp: no match"
    );

    let cal44 = LatencyCalibrator::new(44100.0, 2048);
    let mut x = vec![0.0f32; 777 + 2048 + 1000];
    x[777..777 + 2048].copy_from_slice(cal44.reference());
    let r = cal44.estimate(&x, 4000, 0.30);
    assert!(r.ok() && r.latency_samples == 777, "at 44.1 kHz: {r:?}");
}

struct Rig {
    backend: FakeAudioBackend,
    dev: DeviceId,
    _stream: Box<dyn AudioStream>,
    handle: EngineHandle,
}

fn rig(devices: Vec<FakeDevice>, block: u32, inputs: Vec<u32>, tracks: Vec<Track>) -> Rig {
    let dev = devices[0].info.id.clone();
    let outputs = devices[0].info.outputs.len() as u32;
    let backend = FakeAudioBackend::new(devices);
    let mut e = Engine::new(Arc::new(Transport::new()));
    e.prepare(48000.0, block as usize);
    e.set_tracks(tracks);
    let (cb, handle) = split(e);
    let config = StreamConfig {
        sample_rate: 48000,
        buffer_frames: block,
        input_channels: inputs,
        output_channels: (0..outputs).collect(),
    };
    let mut stream = backend.open(&dev, &config, Box::new(cb)).expect("opens");
    stream.start().unwrap();
    Rig {
        backend,
        dev,
        _stream: stream,
        handle,
    }
}

#[test]
fn the_engine_measures_the_round_trip_on_a_loopback() {
    let device = FakeDevice::interface("fake", 1, 1).with_input(InputSignal::Loopback {
        from_output: 0,
        to_input: 0,
        delay_frames: 1500,
    });
    let mut r = rig(vec![device], 256, vec![0], vec![master()]);
    r.handle.start_latency_calibration(0, 0).unwrap();
    assert!(
        r.handle.start_latency_calibration(0, 0).is_err(),
        "one at a time"
    );
    let before = violations();
    let mut result = None;
    for _ in 0..400 {
        r.backend.pump(&r.dev, 1);
        if let Some(res) = r.handle.latency_calibration_result() {
            result = Some(res);
            break;
        }
    }
    assert_eq!(
        violations() - before,
        0,
        "the measurement allocated on the audio thread"
    );
    let res = result.expect("the measurement finishes within a second and a bit");
    assert!(
        res.ok() && (res.latency_samples - 1500).abs() <= 2,
        "the round trip: {res:?}"
    );
    assert_eq!(
        r.handle.transport().position(),
        0,
        "the transport did not move while measuring"
    );
    assert!(!r.handle.is_calibrating());
}

fn sine(rate: f64, hz: f64) -> InputSignal {
    InputSignal::Generator(Box::new(move |ch, t| {
        let s = (2.0 * std::f64::consts::PI * hz * t as f64 / rate).sin() as f32;
        if ch == 0 { s } else { 0.5 * s }
    }))
}

fn zero_crossings(x: &[f32]) -> usize {
    x.windows(2)
        .filter(|w| (w[0] < 0.0) != (w[1] < 0.0))
        .count()
}

#[test]
fn a_satellite_input_on_another_rate_reaches_a_track_through_the_bridge() {
    let master_dev = FakeDevice::interface("fake", 0, 2);
    let mut sat = FakeDevice::interface("sat", 2, 0).with_latency(32, 0);
    sat.info.default_sample_rate = 44100;
    let sat = sat.with_input(sine(44100.0, 1000.0));
    let sat_id = sat.info.id.clone();
    let mut t = Track::new(1, "From the other box");
    t.set_box_id(id(1));
    t.params().set_monitoring(true);
    t.params().set_input_channels(&[0]); // combined input 0: the satellite's first
    let mut r = rig(vec![master_dev, sat], 480, vec![], vec![master(), t]);

    let failed = r
        .handle
        .open_satellite_inputs(&r.backend, &[(sat_id.clone(), 441)])
        .unwrap();
    assert!(failed.is_empty(), "{failed:?}");
    assert_eq!(
        r.handle.total_inputs(),
        2,
        "the satellite's two after the device's none"
    );
    let lat = r.handle.input_latency_for(0);
    assert!(
        lat > 32 + 960 && lat < 32 + 960 + 200,
        "its own latency plus the bridge's: {lat}"
    );

    // Ten milliseconds of each, in turn, as the two clocks would run.
    let before = violations();
    for _ in 0..200 {
        r.backend.pump(&sat_id, 1);
        r.backend.pump(&r.dev, 1);
    }
    assert_eq!(
        violations() - before,
        0,
        "the bridge allocated on an audio thread"
    );
    let out = r.backend.take_output(&r.dev, 0);
    let tail = &out[out.len() - 4800..];
    let crossings = zero_crossings(tail);
    let peak = tail.iter().fold(0.0f32, |m, v| m.max(v.abs()));
    assert!(
        (198..=202).contains(&crossings),
        "1 kHz at the master rate: {crossings} crossings in 0.1 s"
    );
    assert!((peak - 1.0).abs() < 0.02, "at its level: {peak}");
    assert!(
        tail.windows(64).all(|w| w.iter().any(|v| *v != 0.0)),
        "and no underrun gap"
    );
}

#[test]
fn the_drift_controller_keeps_a_fast_satellite_from_overrunning() {
    let master_dev = FakeDevice::interface("fake", 0, 2);
    let sat = FakeDevice::interface("sat", 1, 0).with_input(sine(48000.0, 500.0));
    let sat_id = sat.info.id.clone();
    let mut t = Track::new(1, "Fast");
    t.set_box_id(id(1));
    t.params().set_monitoring(true);
    t.params().set_input_channels(&[0]);
    let mut r = rig(vec![master_dev, sat], 480, vec![], vec![master(), t]);
    // 485 frames a block against the master's 480: a clock 1% fast. Uncorrected, the bridge would
    // gain 5 frames a block -- 10,000 over this run, ten times the two blocks it holds.
    r.handle
        .open_satellite_inputs(&r.backend, &[(sat_id.clone(), 485)])
        .unwrap();
    let mut fills = Vec::new();
    for _ in 0..2000 {
        r.backend.pump(&sat_id, 1);
        r.backend.pump(&r.dev, 1);
        let _ = r.backend.take_output(&r.dev, 0);
        fills.push(r.handle.satellite_inputs().next().unwrap().bridge_fill());
    }
    let settled = &fills[1000..];
    let (lo, hi) = (settled.iter().min().unwrap(), settled.iter().max().unwrap());
    assert!(
        *lo > 480 && *hi < 1700,
        "the bridge holds near two blocks (960): {lo}..{hi}"
    );
    for _ in 0..10 {
        r.backend.pump(&sat_id, 1);
        r.backend.pump(&r.dev, 1);
    }
    let out = r.backend.take_output(&r.dev, 0);
    assert!(
        out.windows(32).all(|w| w.iter().any(|v| *v != 0.0)),
        "and the signal is whole"
    );
}

#[test]
fn master_outputs_past_the_device_reach_a_satellite_output() {
    let master_dev = FakeDevice::interface("fake", 0, 2);
    let sat = FakeDevice::interface("satout", 0, 2);
    let sat_id = sat.info.id.clone();
    let mut t = Track::new(1, "DC");
    t.set_box_id(id(1));
    t.add_clip(AudioClip::from_channels(
        "dc",
        vec![vec![0.25; 200_000]; 2],
        0,
    ));
    let mut r = rig(vec![master_dev, sat], 480, vec![], vec![master(), t]);
    r.handle
        .open_satellite_outputs(&r.backend, &[(sat_id.clone(), 480)])
        .unwrap();
    r.handle.live().set_master_outputs(&[2, 3]); // the satellite's pair
    r.handle.transport().play();
    let before = violations();
    for _ in 0..100 {
        r.backend.pump(&r.dev, 1);
        r.backend.pump(&sat_id, 1);
    }
    assert_eq!(
        violations() - before,
        0,
        "the bridge allocated on an audio thread"
    );
    let own = r.backend.take_output(&r.dev, 0);
    assert!(
        own.iter().all(|v| *v == 0.0),
        "the device's own pair is not the master bus now"
    );
    let sat_out = r.backend.take_output(&sat_id, 1);
    let tail = &sat_out[sat_out.len() - 480..];
    assert!(
        tail.iter().all(|v| (v - 0.25).abs() < 1.0e-3),
        "the satellite plays the mix: {}",
        tail[0]
    );
}

/// A device named as a satellite input AND output opens once, duplex (C++ `AudioDevicePool`): the
/// main output moved to another device leaves the old one in both lists, and a second stream on
/// it was refused as busy.
#[test]
fn a_satellite_in_both_lists_opens_once_and_runs_both_ways() {
    let master_dev = FakeDevice::interface("fake", 0, 2);
    let both = FakeDevice::interface("both", 2, 2).with_input(sine(48000.0, 1000.0));
    let both_id = both.info.id.clone();
    let mut t = Track::new(1, "Through");
    t.set_box_id(id(1));
    t.params().set_monitoring(true);
    t.params().set_input_channels(&[0]); // the satellite's first input
    let mut r = rig(vec![master_dev, both], 480, vec![], vec![master(), t]);

    let failed = r
        .handle
        .open_satellite_inputs(&r.backend, &[(both_id.clone(), 480)])
        .unwrap();
    assert!(failed.is_empty(), "inputs: {failed:?}");
    let failed = r
        .handle
        .open_satellite_outputs(&r.backend, &[(both_id.clone(), 480)])
        .unwrap();
    assert!(failed.is_empty(), "outputs, on the same device: {failed:?}");
    assert_eq!(
        (
            r.handle.total_inputs(),
            r.handle.satellite_outputs().count()
        ),
        (2, 1),
        "its inputs after the device's none, and its outputs"
    );
    r.handle.live().set_master_outputs(&[2, 3]); // the satellite's own pair
    for _ in 0..200 {
        r.backend.pump(&both_id, 1);
        r.backend.pump(&r.dev, 1);
    }
    let out = r.backend.take_output(&both_id, 0);
    let tail = &out[out.len() - 4800..];
    let crossings = zero_crossings(tail);
    assert!(
        (198..=202).contains(&crossings),
        "its own input, through a track, comes back out of it: {crossings} crossings in 0.1 s"
    );
}

/// A measurement given up (C++ `cancelLatencyCalibration`: the dialog closed mid-run, or its
/// timeout on a stalled device): the next starts at once, and its result is its own -- never the
/// cancelled run's capture coming back late.
#[test]
fn a_cancelled_measurement_lets_the_next_start_and_never_answers_for_it() {
    let device = FakeDevice::interface("fake", 1, 1).with_input(InputSignal::Loopback {
        from_output: 0,
        to_input: 0,
        delay_frames: 1500,
    });
    let mut r = rig(vec![device], 256, vec![0], vec![master()]);
    r.handle.start_latency_calibration(0, 0).unwrap();
    r.backend.pump(&r.dev, 20); // well into it
    r.handle.cancel_latency_calibration();
    assert!(!r.handle.is_calibrating(), "given up at once");
    r.handle
        .start_latency_calibration(0, 0)
        .expect("the next starts at once");
    let mut result = None;
    for _ in 0..400 {
        r.backend.pump(&r.dev, 1);
        if let Some(res) = r.handle.latency_calibration_result() {
            result = Some(res);
            break;
        }
    }
    let res = result.expect("the new measurement finishes");
    assert!(
        res.ok() && (res.latency_samples - 1500).abs() <= 2,
        "its own round trip, not the half-captured one: {res:?}"
    );
}

#[test]
fn a_measurement_on_a_stalled_device_can_be_given_up() {
    let device = FakeDevice::interface("fake", 1, 1);
    let mut r = rig(vec![device], 256, vec![0], vec![master()]);
    r.handle.start_latency_calibration(0, 0).unwrap();
    // The device delivers no blocks at all.
    r.handle.cancel_latency_calibration();
    assert!(
        r.handle.start_latency_calibration(0, 0).is_ok(),
        "no longer \"already running\""
    );
    assert!(r.handle.latency_calibration_result().is_none());
}

/// C++ `AudioEngine::startRecording`: a take is aligned with the manual input offset of ITS OWN
/// device -- a satellite's for a track recording from a satellite, never the main device's.
#[test]
fn a_take_from_a_satellite_is_aligned_with_that_devices_own_offset() {
    let master_dev = FakeDevice::interface("fake", 0, 2);
    let sat = FakeDevice::interface("sat", 2, 0).with_input(sine(48000.0, 1000.0));
    let (sat_id, sat_name) = (sat.info.id.clone(), sat.info.name.clone());
    let mut t = Track::new(1, "From the other box");
    t.set_box_id(id(1));
    t.params().set_armed(true);
    t.params().set_input_channels(&[0]);
    let mut r = rig(vec![master_dev, sat], 480, vec![], vec![master(), t]);
    let failed = r
        .handle
        .open_satellite_inputs(&r.backend, &[(sat_id.clone(), 480)])
        .unwrap();
    assert!(failed.is_empty(), "{failed:?}");
    assert_eq!(r.handle.satellite_input_name(0), Some(sat_name.as_str()));

    let dir = std::env::temp_dir().join(format!("zonus-sat-offset-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = r.handle.input_latency_for(0);
    let head = |r: &mut Rig, sat_offset: i64| {
        let opts = zonus_engine::live_record::RecordOptions {
            count_in_bars: 0,
            bit_depth: 32,
            dir: dir.clone(),
            input_offset: 1000,
            output_offset: 0,
            satellite_input_offsets: vec![(sat_name.clone(), sat_offset)],
        };
        r.handle.start_recording(&opts).expect("starts");
        for _ in 0..20 {
            r.backend.pump(&sat_id, 1);
            r.backend.pump(&r.dev, 1);
        }
        r.handle.stop_recording().unwrap();
        r.backend.pump(&r.dev, 1);
        let takes = r.handle.finish_recording().expect("given back").unwrap();
        takes[0].source_offset
    };
    let (none, seven) = (head(&mut r, 0), head(&mut r, 7));
    let _ = std::fs::remove_dir_all(&dir);
    assert_eq!(
        seven - none,
        7,
        "the satellite's offset moves the head ({none} -> {seven}); the main device's 1000 does not"
    );
    assert!(
        (none - path).abs() < 100,
        "the head is the satellite's own path ({path}, its bridge included), without the main \
         device's 1000: {none}"
    );
}
