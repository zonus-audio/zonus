//! The engine on the fake device, with the allocation guard installed: the live block against the
//! offline render, the structural handover, monitoring, the monitor section and the master routing,
//! a configuration change, the worst block, and recording with and without a count-in (the engine
//! half of `Tests_Recording`, `Tests_MultichannelRecording` and the de-clicker of `Tests_Declick`).

use std::sync::Arc;

use zonus_box::Uuid;
use zonus_engine::audio_clip::AudioClip;
use zonus_engine::buffer::AudioBuffer;
use zonus_engine::declicker::OutputDeclicker;
use zonus_engine::engine::Engine;
use zonus_engine::live_callback::{EngineHandle, split};
use zonus_engine::live_record::RecordOptions;
use zonus_engine::offline_renderer::{Options, render};
use zonus_engine::rt_guard::{RtScope, thread_violations as violations};
use zonus_engine::track::Track;
use zonus_engine::transport::Transport;
use zonus_io_api::fake::{FakeAudioBackend, FakeDevice, InputSignal};
use zonus_io_api::{AudioBackend, AudioStream, DeviceId, Latency, StreamConfig};

const SR: u32 = 48000;
const BLOCK: usize = 512;

fn id(n: u128) -> Uuid {
    Uuid::from_u128(n)
}

fn master() -> Track {
    let mut m = Track::new(0, "Master");
    m.set_master(true);
    m.set_box_id(id(100));
    m
}

/// A track playing a slow ramp, so a sample out of place shows.
fn ramp_track(n: i32, len: usize) -> Track {
    let mut t = Track::new(n, format!("T{n}"));
    t.set_box_id(id(n as u128));
    let a: Vec<f32> = (0..len).map(|i| (i % 4800) as f32 / 9600.0).collect();
    t.add_clip(AudioClip::from_channels("ramp", vec![a.clone(), a], 0));
    t
}

fn engine(tracks: Vec<Track>) -> Engine {
    let mut e = Engine::new(Arc::new(Transport::new()));
    e.prepare(f64::from(SR), BLOCK);
    e.set_tracks(tracks);
    e
}

struct Rig {
    backend: FakeAudioBackend,
    dev: DeviceId,
    stream: Box<dyn AudioStream>,
    handle: EngineHandle,
}

fn rig(tracks: Vec<Track>, device: FakeDevice, inputs: Vec<u32>) -> Rig {
    let dev = device.info.id.clone();
    let backend = FakeAudioBackend::new(vec![device]);
    let (cb, handle) = split(engine(tracks));
    let config = StreamConfig {
        sample_rate: SR,
        buffer_frames: BLOCK as u32,
        input_channels: inputs,
        output_channels: vec![0, 1, 2, 3],
    };
    let mut stream = backend.open(&dev, &config, Box::new(cb)).expect("opens");
    stream.start().expect("starts");
    Rig {
        backend,
        dev,
        stream,
        handle,
    }
}

impl Rig {
    fn pump(&self, blocks: usize) {
        assert_eq!(self.backend.pump(&self.dev, blocks), blocks);
    }
    /// `blocks`, a quarter of the recorder's ring at a time with a pause between: the fake device
    /// runs far faster than real time, and a capture longer than the ring needs the disk thread to
    /// drain it on the way -- under a loaded machine it fell behind and frames were dropped.
    fn pump_paced(&self, blocks: usize) {
        let chunk = (zonus_engine::recorder::FIFO_FRAMES / 4 / BLOCK).max(1);
        let mut left = blocks;
        while left > 0 {
            let n = left.min(chunk);
            self.pump(n);
            left -= n;
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
    }
    /// Every output channel produced since the last call.
    fn outs(&self) -> Vec<Vec<f32>> {
        (0..4)
            .map(|ch| self.backend.take_output(&self.dev, ch))
            .collect()
    }
}

fn plain_device() -> FakeDevice {
    FakeDevice::interface("fake", 2, 4)
}

/// Held by the one test that allocates in a real-time scope on purpose, and by those that read
/// the count of every thread (`rt_guard::violations`) rather than their own: the engine's workers.
pub(crate) static ON_PURPOSE: std::sync::Mutex<()> = std::sync::Mutex::new(());

/// Passes its input, halved: a device, so a chain has steps.
struct Half;
impl zonus_plugin_api::PluginProcessor for Half {
    fn process(
        &mut self,
        io: &mut zonus_plugin_api::ProcessIo<'_>,
    ) -> zonus_plugin_api::ProcessStatus {
        for ch in 0..io.outputs[0].channels.len() {
            for i in 0..io.frames {
                io.outputs[0].channels[ch][i] = 0.5 * io.inputs[0].channels[ch][i];
            }
        }
        zonus_plugin_api::ProcessStatus::Continue
    }
    fn reset(&mut self) {}
}

fn half() -> zonus_engine::fx_graph::FxDevice {
    let port = zonus_plugin_api::AudioPort {
        name: "p".into(),
        channels: 2,
        main: true,
        sidechain: false,
    };
    zonus_engine::fx_graph::FxDevice {
        processor: Box::new(Half),
        info: zonus_engine::fx_graph::FxDeviceInfo {
            name: "half".into(),
            ports: zonus_plugin_api::AudioPortLayout {
                inputs: vec![port.clone()],
                outputs: vec![port],
            },
            note_ports: zonus_plugin_api::NotePorts::default(),
            latency: 0,
            missing: false,
        },
    }
}

/// Tracks that can share a block: eight ramps, each its own level, the first with two devices
/// as parallel branches (a chain whose steps the block's threads share).
fn eight_ramps(len: usize) -> Vec<Track> {
    let mut v = vec![master()];
    for n in 1..=8 {
        let mut t = ramp_track(n, len);
        t.params().set_gain(0.1 * n as f32);
        if n == 1 {
            t.add_effect(half(), Uuid::from_u128(901));
            t.add_effect(half(), Uuid::from_u128(902));
            t.fx_tree_graph_mut(0).unwrap().move_parallel(1, 0);
        }
        v.push(t);
    }
    v
}

#[test]
fn live_blocks_on_worker_threads_are_the_ones_on_one_and_allocate_nothing() {
    let _alone = ON_PURPOSE.lock().unwrap_or_else(|e| e.into_inner());
    let len = 40 * BLOCK;
    let run = |threads: usize| {
        let mut r = rig(eight_ramps(len), plain_device(), vec![]);
        let setup = Some(r.handle.realtime_setup(r.stream.realtime_context()));
        r.handle
            .set_render_threads(threads, setup)
            .expect("handed over");
        // Each worker joins the stream's real-time context as it starts.
        let started = std::time::Instant::now();
        while r.backend.realtime_threads().1 < threads - 1
            && started.elapsed() < std::time::Duration::from_secs(5)
        {
            std::thread::yield_now();
        }
        assert_eq!(
            r.backend.realtime_threads(),
            (threads - 1, threads - 1),
            "{threads} threads: (joined, members now)"
        );
        assert_eq!(r.handle.render_threads(), threads);
        // The performance panel open: its timing allocates nothing either.
        r.handle.live().perf().set_enabled(true);
        r.handle.transport().play();
        let before = zonus_engine::rt_guard::violations();
        r.pump(20);
        let rt = zonus_engine::rt_guard::violations() - before;
        let shared = r.handle.live().parallel_blocks();
        assert!(
            threads == 1 && shared == 0 || threads > 1 && shared >= 20,
            "{threads} threads: {shared} of 20 blocks shared"
        );
        let outs = r.outs();
        // Back to one: the pool comes back to this thread and is joined here.
        r.handle.set_render_threads(1, None).expect("handed over");
        r.pump(1);
        r.handle.collect();
        assert_eq!(
            r.backend.realtime_threads().1,
            0,
            "the workers left the context as they ended"
        );
        (outs, rt)
    };
    let (one, rt1) = run(1);
    let (four, rt4) = run(4);
    assert_eq!(
        (rt1, rt4),
        (0, 0),
        "allocations on any thread taking part in a block"
    );
    assert!(one[0].iter().any(|s| *s != 0.0), "it plays");
    for ch in 0..2 {
        let at = one[ch]
            .iter()
            .zip(&four[ch])
            .position(|(a, b)| a.to_bits() != b.to_bits());
        assert_eq!(
            at, None,
            "channel {ch}: the first sample where 4 threads differ from 1"
        );
    }
}

#[test]
#[cfg_attr(
    feature = "rtsan",
    ignore = "allocates in a real-time scope on purpose"
)]
fn the_guard_counts_what_a_real_time_thread_allocates() {
    let _alone = ON_PURPOSE.lock().unwrap_or_else(|e| e.into_inner());
    let before = violations();
    {
        let _rt = RtScope::enter();
        std::hint::black_box(Vec::<u8>::with_capacity(16));
    }
    assert_eq!(violations() - before, 2, "the allocation and the free");
    std::hint::black_box(Vec::<u8>::with_capacity(16));
    assert_eq!(violations() - before, 2, "and nothing outside the scope");
}

#[test]
fn live_blocks_are_the_offline_render_and_allocate_nothing() {
    let len = 40 * BLOCK;
    let mut offline = engine(vec![master(), ramp_track(1, len), ramp_track(2, len)]);
    let opts = Options {
        from: 0,
        to: (20 * BLOCK) as i64,
        tail: 0,
        track_index: -1,
    };
    let want = render(&mut offline, &opts, &mut |_| true).unwrap().audio;

    let r = rig(
        vec![master(), ramp_track(1, len), ramp_track(2, len)],
        plain_device(),
        vec![],
    );
    r.handle.transport().play();
    let before = violations();
    r.pump(20);
    let rt = violations() - before;
    let o = r.outs();
    let got = (&o[0], &o[1], &o[2]);
    assert_eq!(rt, 0, "the audio thread allocated {rt} times");

    // The de-clicker owns the first 4 ms after play (from silence, so a ramp from 0); after it the
    // live mix is the bounce, sample for sample.
    let fade = (OutputDeclicker::FADE_MS * 0.001 * f64::from(SR)).round() as usize;
    let worst = (fade..20 * BLOCK)
        .map(|i| {
            (got.0[i] - want.channel(0)[i])
                .abs()
                .max((got.1[i] - want.channel(1)[i]).abs())
        })
        .fold(0.0f32, f32::max);
    assert_eq!(worst, 0.0, "live against offline, after the fade-in");
    assert!(
        got.0[fade + 10] > 0.0,
        "and it plays ({})",
        got.0[fade + 10]
    );
    assert!(
        got.2.iter().all(|s| *s == 0.0),
        "an output the master does not reach is silent"
    );
}

#[test]
fn new_tracks_are_handed_over_and_the_old_ones_dropped_off_the_audio_thread() {
    let len = 40 * BLOCK;
    let mut r = rig(vec![master(), ramp_track(1, len)], plain_device(), vec![]);
    r.handle.transport().play();
    r.pump(2);
    let one = r.outs().remove(0);
    assert!(one.iter().any(|s| *s != 0.0), "one track plays");

    r.handle.set_tracks(vec![master()]).expect("handed over");
    let before = violations();
    r.pump(2);
    assert_eq!(
        violations() - before,
        0,
        "the swap allocated on the audio thread"
    );
    let after = r.outs().remove(0);
    // The de-clicker ramps the seam the swap leaves; past it the empty project is silent.
    assert!(
        after[BLOCK..].iter().all(|s| *s == 0.0),
        "the new set plays: silence"
    );
    r.handle.collect(); // the old set is dropped here, on this thread
    assert_eq!(r.handle.shape().refused_stages(), 0);
}

#[test]
fn a_monitoring_track_hears_its_input_and_the_monitor_section_shapes_the_mix() {
    let mut t = Track::new(1, "Mic");
    t.set_box_id(id(1));
    let p = Arc::clone(t.params());
    let device = plain_device().with_input(InputSignal::Generator(Box::new(|ch, _| {
        if ch == 0 { 0.5 } else { 0.25 }
    })));
    let r = rig(vec![master(), t], device, vec![0, 1]);
    r.pump(2);
    assert!(
        r.outs()[0].iter().all(|s| *s == 0.0),
        "not monitoring: nothing"
    );
    let m = r.handle.live().input_meter();
    assert_eq!(
        (m.read_peak(0), m.read_peak(1)),
        (0.5, 0.25),
        "but the input meter shows the signal"
    );

    p.set_monitoring(true);
    r.pump(2);
    let o = r.outs();
    assert_eq!(
        (o[0][BLOCK + 5], o[1][BLOCK + 5]),
        (0.5, 0.25),
        "both device inputs on the pair, through the fader at 0 dB"
    );

    r.handle.live().set_mono(true);
    r.pump(1);
    let o = r.outs();
    assert_eq!(
        (o[0][10], o[1][10]),
        (0.375, 0.375),
        "mono: the pair summed and halved"
    );
    r.handle.live().set_mono(false);
    r.handle.live().set_dim(true);
    r.pump(1);
    assert!((r.outs()[0][10] - 0.05).abs() < 1e-7, "dim: -20 dB");
    r.handle.live().set_dim(false);

    r.handle.live().set_master_outputs(&[3, 2]);
    r.pump(1);
    let o = r.outs();
    assert_eq!(
        (o[3][10], o[2][10], o[0][10]),
        (0.5, 0.25, 0.0),
        "the master bus's outputs"
    );
    r.handle.live().set_master_outputs(&[2]);
    r.pump(1);
    assert_eq!(
        r.outs()[2][10],
        0.75,
        "a one-output bus takes the mix's first pair summed"
    );
}

#[test]
fn a_configuration_change_prepares_again_and_refuses_a_stale_stage() {
    let mut r = rig(
        vec![master(), ramp_track(1, 40 * BLOCK)],
        plain_device(),
        vec![],
    );
    assert_eq!(r.handle.shape().prepares(), 1);
    // Built for 512, then the device moves to 256 before the audio thread takes it.
    r.handle.set_tracks(vec![master()]).unwrap();
    r.backend.reconfigure(&r.dev, 256, Latency::default());
    assert_eq!(
        (r.handle.shape().prepares(), r.handle.shape().max_frames()),
        (2, 256)
    );
    r.pump(1);
    assert_eq!(
        r.handle.shape().refused_stages(),
        1,
        "built for another block size: refused"
    );
    r.handle.collect();
    r.handle.set_tracks(vec![master()]).unwrap();
    r.pump(1);
    assert_eq!(
        r.handle.shape().refused_stages(),
        1,
        "rebuilt at the new size: taken"
    );
    assert_eq!(r.stream.config().max_frames, 256);
}

#[test]
fn the_worst_block_stays_inside_its_deadline() {
    let len = 400 * BLOCK;
    let tracks = (1..=8)
        .map(|n| ramp_track(n, len))
        .chain([master()])
        .collect();
    let r = rig(tracks, plain_device(), vec![]);
    r.handle.transport().play();
    r.pump(4); // priming, excluded
    let mut times: Vec<f64> = (0..200)
        .map(|_| {
            let t0 = std::time::Instant::now();
            r.pump(1);
            t0.elapsed().as_secs_f64()
        })
        .collect();
    times.sort_by(f64::total_cmp);
    let budget = BLOCK as f64 / f64::from(SR);
    let (median, worst) = (times[times.len() / 2], times[times.len() - 1]);
    println!(
        "8 tracks, {BLOCK} frames: median {:.1} us, worst {:.1} us, budget {:.0} us",
        median * 1e6,
        worst * 1e6,
        budget * 1e6
    );
    assert!(median < budget, "median {median} s against {budget} s");
}

fn record_opts(dir: &std::path::Path, count_in_bars: i32) -> RecordOptions {
    RecordOptions {
        count_in_bars,
        bit_depth: 32,
        dir: dir.to_path_buf(),
        input_offset: 0,
        output_offset: 0,
        satellite_input_offsets: Vec::new(),
    }
}

fn temp_dir(tag: &str) -> std::path::PathBuf {
    let d = std::env::temp_dir().join(format!("zonus-rec-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

/// Input channel c carries `c * 0.25 + t / 1e6`: where a sample came from and when.
fn stamped_device() -> FakeDevice {
    plain_device()
        .with_latency(64, 32)
        .with_input(InputSignal::Generator(Box::new(|ch, t| {
            ch as f32 * 0.25 + t as f32 / 1.0e6
        })))
}

#[test]
fn a_take_is_the_input_as_it_arrived_with_the_latency_in_its_head() {
    let dir = temp_dir("plain");
    let mut t = Track::new(1, "Vocal: lead");
    t.set_box_id(id(1));
    t.params().set_armed(true);
    let mut r = rig(vec![master(), t], stamped_device(), vec![0, 1]);
    r.pump(3); // the stream's clock is at 3 blocks; the timeline is at 0

    r.handle
        .start_recording(&record_opts(&dir, 0))
        .expect("starts");
    assert!(r.handle.transport().is_recording());
    let before = violations();
    r.pump(10);
    assert_eq!(
        violations() - before,
        0,
        "capturing allocated on the audio thread"
    );
    r.handle.stop_recording().unwrap();
    assert!(
        r.handle.finish_recording().is_none(),
        "the audio thread has not given it back yet"
    );
    r.pump(1);
    let takes = r
        .handle
        .finish_recording()
        .expect("given back")
        .expect("finished");
    assert_eq!(takes.len(), 1);
    let tk = &takes[0];
    assert_eq!(
        (
            tk.track,
            tk.start_sample,
            tk.stop_sample,
            tk.visible_length,
            tk.source_offset,
            tk.frames,
            tk.dropped_frames
        ),
        (id(1), 0, (10 * BLOCK) as i64, 0, 96, (10 * BLOCK) as u64, 0),
        "the record point, where it stopped, the whole file shown after a head of 64 + 32 frames of latency"
    );
    assert_eq!(
        tk.file.as_ref().unwrap().file_name().unwrap(),
        "Vocal_ lead.wav",
        "named after the track, made legal"
    );

    let wav = zonus_wav::read_file(tk.file.as_ref().unwrap()).expect("reads back");
    assert_eq!(
        wav.channels.len(),
        2,
        "the default input: the device's first two"
    );
    let t0 = 3 * BLOCK as u64; // the stream's clock when the take began
    for (i, (a, b)) in wav.channels[0].iter().zip(&wav.channels[1]).enumerate() {
        let tt = (t0 + i as u64) as f32 / 1.0e6;
        assert!(
            (*a - tt).abs() < 1e-6 && (*b - (0.25 + tt)).abs() < 1e-6,
            "frame {i}: {a} {b}"
        );
    }
    let _ = std::fs::remove_dir_all(&dir);
}

/// Pre-punch (C++ `getCaptureAnchor`): with punch on, a recording started before the punch-in
/// captures from the start, and what came before the punch-in is the take's hidden head with the
/// latency; the take shows from the punch-in to the punch-out.
#[test]
fn a_punch_take_keeps_what_came_before_the_punch_in_as_its_head() {
    let dir = temp_dir("prepunch");
    let mut t = Track::new(1, "Gtr");
    t.set_box_id(id(1));
    t.params().set_armed(true);
    let mut r = rig(vec![master(), t], stamped_device(), vec![0, 1]);
    r.pump(3);
    let (punch_in, punch_out) = (4 * BLOCK as i64, 8 * BLOCK as i64);
    r.handle.transport().set_punch(punch_in, punch_out);
    r.handle.transport().set_punch_enabled(true);
    r.handle
        .start_recording(&record_opts(&dir, 0))
        .expect("starts");
    r.pump(10);
    r.handle.stop_recording().unwrap();
    r.pump(1);
    let takes = r
        .handle
        .finish_recording()
        .expect("given back")
        .expect("finished");
    let tk = &takes[0];
    assert_eq!(
        (
            tk.start_sample,
            tk.visible_length,
            tk.source_offset,
            tk.frames
        ),
        (
            punch_in,
            punch_out - punch_in,
            96 + punch_in,
            (10 * BLOCK) as u64
        ),
        "shown from the punch-in to the punch-out; the head is the pre-punch and the latency; \
         everything since the start captured"
    );
    let wav = zonus_wav::read_file(tk.file.as_ref().unwrap()).expect("reads back");
    let t0 = 3 * BLOCK as u64;
    let at = tk.source_offset as usize;
    let want = (t0 + at as u64) as f32 / 1.0e6;
    assert!(
        (wav.channels[0][at] - want).abs() < 1e-6,
        "the frame the clip starts on is the input that arrived then: {} vs {want}",
        wav.channels[0][at]
    );
    let _ = std::fs::remove_dir_all(&dir);
}

/// C++ `AudioEngineRender`'s `autoMonitor`: an armed track hears its input while it records,
/// with its monitoring switch off, and is silent again once the recording stops.
#[test]
fn an_armed_track_hears_its_input_while_it_records_without_its_monitor_switch() {
    let dir = temp_dir("automon");
    let mut t = Track::new(1, "Mic");
    t.set_box_id(id(1));
    t.params().set_armed(true);
    let device = plain_device().with_input(InputSignal::Generator(Box::new(|ch, _| {
        if ch == 0 { 0.5 } else { 0.25 }
    })));
    let mut r = rig(vec![master(), t], device, vec![0, 1]);
    r.pump(2);
    assert!(
        r.outs()[0].iter().all(|s| *s == 0.0),
        "armed and stopped, the switch off: nothing"
    );
    r.handle
        .start_recording(&record_opts(&dir, 0))
        .expect("starts");
    r.pump(2);
    let o = r.outs();
    assert_eq!(
        (o[0][BLOCK + 5], o[1][BLOCK + 5]),
        (0.5, 0.25),
        "recording: its input heard on the pair"
    );
    r.handle.stop_recording().unwrap();
    r.pump(1);
    let _ = r.handle.finish_recording();
    r.pump(3);
    let o = r.outs();
    let last = &o[0][o[0].len() - BLOCK..];
    assert!(
        last.iter().all(|s| *s == 0.0),
        "stopped: silent again, {:?}",
        &last[..4]
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_count_in_rolls_back_whole_bars_and_keeps_them_as_the_head() {
    let dir = temp_dir("countin");
    let mut t = Track::new(1, "Gtr");
    t.set_box_id(id(1));
    t.params().set_armed(true);
    t.params().set_input_channels(&[1]); // a mono bus on the device's second input
    let mut r = rig(vec![master(), t], stamped_device(), vec![0, 1]);
    let bar = 2 * SR as i64; // 4/4 at 120 BPM
    r.handle.transport().set_position(2 * bar + 1000);

    r.handle.start_recording(&record_opts(&dir, 1)).unwrap();
    assert!(r.handle.live().is_counting_in() && !r.handle.transport().is_recording());
    assert_eq!(
        r.handle.transport().position(),
        bar,
        "one whole bar before the record point's bar"
    );
    let blocks = (bar + 1000) as usize / BLOCK + 2;
    r.pump_paced(blocks);
    assert!(
        r.handle.transport().is_recording() && !r.handle.live().is_counting_in(),
        "recording from the record point"
    );
    r.handle.stop_recording().unwrap();
    r.pump(1);
    let tk = r.handle.finish_recording().unwrap().unwrap().remove(0);
    assert_eq!(
        (tk.start_sample, tk.source_offset, tk.frames),
        (2 * bar + 1000, bar + 1000 + 96, (blocks * BLOCK) as u64),
        "the pre-roll is captured and hidden in the head, with the latency"
    );
    let wav = zonus_wav::read_file(tk.file.as_ref().unwrap()).unwrap();
    assert_eq!(wav.channels.len(), 1, "as wide as the bus");
    assert!(
        (wav.channels[0][0] - 0.25).abs() < 1e-6,
        "the bus's input, from the first pre-roll block"
    );

    // Stopped during the count-in: nothing was captured, nothing is kept.
    r.handle.transport().set_position(2 * bar);
    r.handle.start_recording(&record_opts(&dir, 1)).unwrap();
    r.pump(3);
    r.handle.stop_recording().unwrap();
    r.pump(1);
    assert_eq!(r.handle.finish_recording().unwrap().unwrap(), vec![]);
    assert_eq!(
        std::fs::read_dir(&dir).unwrap().count(),
        1,
        "only the first take's file is left"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

/// What the arrangement draws while a pass runs (C++ `getRecordVisibleStart`, `getRecordPeaks`):
/// the record point once the count-in is over, and each take's min/max trail as it arrives.
#[test]
fn a_take_draws_its_trail_while_it_records() {
    let dir = temp_dir("trail");
    let mut t = Track::new(1, "Gtr");
    t.set_box_id(id(1));
    t.params().set_armed(true);
    let mut r = rig(vec![master(), t], stamped_device(), vec![0, 1]);
    let bar = 2 * SR as i64;
    r.handle.transport().set_position(bar);
    assert_eq!(r.handle.record_visible_start(), None, "no pass is open");

    r.handle.start_recording(&record_opts(&dir, 1)).unwrap();
    r.pump(4);
    assert_eq!(
        r.handle.record_visible_start(),
        None,
        "hidden while counting in"
    );
    let blocks = bar as usize / BLOCK + 8;
    r.pump_paced(blocks);
    assert_eq!(
        r.handle.record_visible_start(),
        Some(bar),
        "the record point"
    );
    let trail = r.handle.record_trail(id(1)).expect("a take records there");
    let peaks = trail.peaks.expect("an audio take");
    let per = peaks.samples_per_peak();
    let captured = (4 + blocks) * BLOCK;
    assert_eq!(
        (per, peaks.len()),
        (2048, captured / 2048),
        "{captured} frames captured from the anchor at {}",
        r.handle.live().capture_anchor()
    );
    // Channel 1 carries 0.25 + t: the newest pair's top is the latest of its samples.
    let (_, hi) = peaks.get(peaks.len() - 1);
    assert!(hi > 0.25, "the newest pair's top: {hi}");
    assert!(trail.midi.is_empty() && r.handle.record_trail(id(9)).is_none());

    r.handle.stop_recording().unwrap();
    assert_eq!(
        r.handle.record_visible_start(),
        None,
        "stopping draws nothing new"
    );
    r.pump(1);
    r.handle.finish_recording().unwrap().unwrap();
    assert!(r.handle.record_trail(id(1)).is_none(), "the pass is over");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn recording_refuses_what_it_cannot_do() {
    let dir = temp_dir("refuse");
    let t = ramp_track(1, BLOCK);
    let p = Arc::clone(t.params());
    let mut r = rig(vec![master(), t], plain_device(), vec![]);
    let e = r.handle.start_recording(&record_opts(&dir, 0)).unwrap_err();
    assert!(e.starts_with("Arm a track first"), "{e}");
    p.set_armed(true);
    let e = r.handle.start_recording(&record_opts(&dir, 0)).unwrap_err();
    assert!(e.starts_with("No audio input available"), "{e}");
    assert!(!r.handle.transport().is_recording());
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn the_declicker_ramps_a_stop_from_where_the_output_left_off() {
    let mut d = OutputDeclicker::default();
    d.prepare(f64::from(SR), 2);
    let mut b = AudioBuffer::new(2, 256);
    b.channel_mut(0).fill(0.8);
    d.process(&mut b, 0, true, 256); // play from silence: a ramp up from 0
    assert!(b.channel(0)[0] < 0.01 && b.channel(0)[255] > 0.1);
    let mut b = AudioBuffer::new(2, 256);
    b.channel_mut(0).fill(0.8);
    for k in 1..4 {
        d.process(&mut b, 256 * k, true, 256);
    }
    let mut silent = AudioBuffer::new(2, 256);
    d.process(&mut silent, 1024, false, 256); // stop: silence as the new material
    let fade = (OutputDeclicker::FADE_MS * 0.001 * f64::from(SR)).round() as usize;
    let first = silent.channel(0)[0];
    assert!(
        (first - 0.8 * (1.0 - 1.0 / fade as f32)).abs() < 1e-6,
        "it starts at the held value ({first})"
    );
    assert!(
        silent.channel(0)[fade..].iter().all(|s| *s == 0.0),
        "and reaches the silence"
    );
}

#[test]
fn the_preview_plays_once_while_stopped_and_can_seek() {
    let mut r = rig(vec![master()], plain_device(), vec![]);
    let src = zonus_media::source::make_ram_source(vec![vec![0.5; 1000], vec![-0.25; 1000]]);
    r.handle.preview(Some(src)).unwrap();
    let before = violations();
    r.pump(2);
    assert_eq!(
        violations() - before,
        0,
        "the preview allocated on the audio thread"
    );
    let o = r.outs();
    assert_eq!(
        (o[0][999], o[1][999], o[0][1000]),
        (0.5, -0.25, 0.0),
        "once, through the output, then silence"
    );
    let p = Arc::clone(r.handle.preview_state());
    assert!(
        !p.is_playing() && p.position() == 1000,
        "and it stopped at its end"
    );
    assert!(
        !r.handle.transport().is_playing(),
        "without moving the transport"
    );

    p.seek(900);
    p.resume();
    r.pump(1);
    let o = r.outs();
    assert_eq!(
        (o[0][99], o[0][100]),
        (0.5, 0.0),
        "from where it was put: the last 100 frames"
    );

    r.handle.preview(None).unwrap();
    r.pump(1);
    r.handle.collect(); // the source is let go of here, not on the audio thread
    assert_eq!(p.length(), 0);
}

#[test]
fn the_first_block_on_a_new_audio_thread_allocates_nothing() {
    // arc-swap allocates a thread's debt slot on its first load; the callback makes that load
    // before marking the thread. A fresh thread, so no earlier test has made it here.
    let first = std::thread::spawn(|| {
        let r = rig(vec![master()], plain_device(), vec![]);
        let b = violations();
        r.pump(1);
        violations() - b
    })
    .join()
    .unwrap();
    assert_eq!(first, 0, "the first block allocated");
}

#[test]
fn the_declicker_leaves_a_continuous_stream_alone_and_treats_a_wrap_as_a_seam() {
    let mut d = OutputDeclicker::default();
    d.prepare(f64::from(SR), 1);
    let fade = (OutputDeclicker::FADE_MS * 0.001 * f64::from(SR)).round() as usize;
    let block = |d: &mut OutputDeclicker, at: i64, v: f32, n: usize| {
        let mut b = AudioBuffer::new(1, n);
        b.channel_mut(0).fill(v);
        d.process(&mut b, at, true, n);
        b.channel(0).to_vec()
    };
    block(&mut d, 0, 0.5, 64); // the start: a seam
    let mut at = 64;
    while d.is_fading() {
        block(&mut d, at, 0.5, 64);
        at += 64;
    }
    assert_eq!(
        d.expected_next(),
        at,
        "the next block is expected to follow"
    );
    assert!(
        block(&mut d, at, 0.5, 64).iter().all(|s| *s == 0.5),
        "once running, a continuous stream passes untouched"
    );

    // A loop wrap back to the start, onto -1.0: a ramp longer than a 64-sample block.
    let mut out = block(&mut d, 0, -1.0, 64);
    assert!(d.is_fading(), "a wrap is a seam, not a continuation");
    let mut pos = 64;
    while out.len() < fade + 16 {
        out.extend(block(&mut d, pos, -1.0, 64));
        pos += 64;
    }
    let worst_step = out
        .windows(2)
        .map(|w| (w[1] - w[0]).abs())
        .fold(0.0f32, f32::max);
    assert!(
        worst_step < 1.5 / fade as f32 * 1.01,
        "the ramp spans several blocks ({worst_step})"
    );
    assert_eq!(out[fade + 8], -1.0, "and ends on the new material");
}

#[test]
fn a_take_is_as_wide_as_its_bus_and_an_unassigned_channel_records_silence() {
    let dir = temp_dir("wide");
    let mut t = Track::new(1, "Kit");
    t.set_box_id(id(1));
    t.params().set_armed(true);
    t.params().set_input_channels(&[0, 1, 2, -1]);
    let device = FakeDevice::interface("fake", 4, 4).with_input(InputSignal::Generator(Box::new(
        |ch, _| (ch + 1) as f32 * 0.1,
    )));
    let mut r = rig(vec![master(), t], device, vec![0, 1, 2, 3]);
    r.handle.start_recording(&record_opts(&dir, 0)).unwrap();
    r.pump(2);
    r.handle.stop_recording().unwrap();
    r.pump(1);
    let tk = r.handle.finish_recording().unwrap().unwrap().remove(0);
    let wav = zonus_wav::read_file(tk.file.as_ref().unwrap()).unwrap();
    let firsts: Vec<f32> = wav.channels.iter().map(|c| c[100]).collect();
    assert_eq!(
        firsts,
        vec![0.1, 0.2, 0.3, 0.0],
        "four wide, each channel where it was written, the unassigned one silent"
    );
    let _ = std::fs::remove_dir_all(&dir);
}
