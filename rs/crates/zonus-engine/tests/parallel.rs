//! The parallel engine: a block's tracks on several threads give
//! the same samples, bit for bit, as on one, over every kind of routing the block knows -- nested
//! folders, sends on every tap and into a folder, a sidechain, a feedback cycle, a freeze tap. The
//! signals are noise at unrelated levels, so a sum taken in another order would show in the bits.

use std::sync::Arc;

use zonus_box::Uuid;
use zonus_engine::audio_clip::AudioClip;
use zonus_engine::buffer::AudioBuffer;
use zonus_engine::engine::Engine;
use zonus_engine::freeze::render_freeze;
use zonus_engine::fx_graph::{FxDevice, FxDeviceInfo};
use zonus_engine::offline_renderer::{Options, render};
use zonus_engine::track::{Send, SendTap, Track};
use zonus_engine::transport::Transport;
use zonus_plugin_api::{
    AudioPort, AudioPortLayout, NotePorts, PluginProcessor, ProcessIo, ProcessStatus,
};

const SR: f64 = 48000.0;
const BLOCK: usize = 256;
const BLOCKS: usize = 24;

fn id(n: u128) -> Uuid {
    Uuid::from_u128(n)
}

/// Noise in -level..level, its own for each seed.
fn noise(seed: u32, level: f32, len: usize) -> Vec<f32> {
    let mut x = seed.wrapping_mul(2_654_435_761).max(1);
    (0..len)
        .map(|_| {
            x ^= x << 13;
            x ^= x >> 17;
            x ^= x << 5;
            (x as f32 / u32::MAX as f32 - 0.5) * 2.0 * level
        })
        .collect()
}

fn track(n: u128, name: &str) -> Track {
    let mut t = Track::new(n as i32, name);
    t.set_box_id(id(n));
    t
}

fn noisy(n: u128, level: f32) -> Track {
    let mut t = track(n, &format!("T{n}"));
    let len = BLOCKS * BLOCK;
    t.add_clip(AudioClip::from_channels(
        "noise",
        vec![
            noise(n as u32, level, len),
            noise(n as u32 + 77, level, len),
        ],
        0,
    ));
    t
}

fn send(target: u128, gain: f32, pan: f32, tap: SendTap) -> Send {
    Send {
        target: id(target),
        gain,
        pan,
        tap,
        ..Send::default()
    }
}

/// Adds half its sidechain input to its main input: a feed that changes what it plays.
struct Blend;
impl PluginProcessor for Blend {
    fn process(&mut self, io: &mut ProcessIo<'_>) -> ProcessStatus {
        for ch in 0..io.outputs[0].channels.len() {
            for i in 0..io.frames {
                let main = io.inputs[0].channels.get(ch).map_or(0.0, |c| c[i]);
                let sc = io.inputs[1].channels.get(ch).map_or(0.0, |c| c[i]);
                io.outputs[0].channels[ch][i] = main + 0.5 * sc;
            }
        }
        ProcessStatus::Continue
    }
    fn reset(&mut self) {}
}

/// Passes its input through, taking its time: a source that finishes late, so a reader handed out
/// before it would read an unfinished buffer.
struct Slow;
impl PluginProcessor for Slow {
    fn process(&mut self, io: &mut ProcessIo<'_>) -> ProcessStatus {
        let until = std::time::Instant::now() + std::time::Duration::from_micros(300);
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

fn slow() -> FxDevice {
    let port = AudioPort {
        name: "p".into(),
        channels: 2,
        main: true,
        sidechain: false,
    };
    FxDevice {
        processor: Box::new(Slow),
        info: FxDeviceInfo {
            name: "slow".into(),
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

fn blend() -> FxDevice {
    let port = |sidechain: bool| AudioPort {
        name: "p".into(),
        channels: 2,
        main: !sidechain,
        sidechain,
    };
    FxDevice {
        processor: Box::new(Blend),
        info: FxDeviceInfo {
            name: "blend".into(),
            ports: AudioPortLayout {
                inputs: vec![port(false), port(true)],
                outputs: vec![port(false)],
            },
            note_ports: NotePorts::default(),
            latency: 0,
            missing: false,
        },
    }
}

/// Every routing the block does, at once.
fn tangle() -> Vec<Track> {
    let mut master = track(100, "Master");
    master.set_master(true);

    let folder = track(10, "Folder");
    folder.params().set_gain(0.81);
    let mut inner = track(11, "Inner folder");
    inner.set_parent_box_id(id(10));
    inner.params().set_pan(-0.3);

    let mut t1 = noisy(1, 0.31);
    t1.set_parent_box_id(id(10));
    let mut t2 = noisy(2, 0.17);
    t2.set_parent_box_id(id(10));
    t2.set_sends(vec![send(12, 0.43, 0.2, SendTap::PreFx)]);
    let mut t3 = noisy(3, 0.29);
    t3.set_parent_box_id(id(11));
    t3.params().set_gain(0.63);

    let mut t4 = noisy(4, 0.23);
    t4.params().set_gain(0.37);
    t4.set_sends(vec![
        send(12, 0.71, -0.4, SendTap::PreFader),
        send(10, 0.19, 0.0, SendTap::PostFader), // into a folder
    ]);
    let mut t5 = noisy(5, 0.13);
    t5.set_sends(vec![send(12, 0.53, 0.6, SendTap::PostFader)]);

    let mut ret = track(12, "Return");
    ret.params().set_gain(0.9);
    ret.add_effect(blend(), Uuid::nil());

    let mut t6 = noisy(6, 0.41);
    t6.params().set_master_send(false); // heard only through the sidechain
    t6.add_effect(slow(), Uuid::nil());

    // A feedback pair: each sends to the other.
    let mut t7 = noisy(7, 0.11);
    t7.set_sends(vec![send(8, 0.3, 0.0, SendTap::PostFader)]);
    let mut t8 = noisy(8, 0.07);
    t8.set_sends(vec![send(7, 0.3, 0.0, SendTap::PostFader)]);

    vec![master, t3, folder, t5, ret, t1, inner, t8, t4, t6, t2, t7]
}

/// The engine on `tracks`, the return's sidechain hearing T6 before its fader when asked (set once
/// the tracks are prepared, which lays out their feed slots).
fn engine_on(tracks: Vec<Track>, sidechain: bool, threads: usize) -> Engine {
    let mut e = Engine::new(Arc::new(Transport::new()));
    e.prepare(SR, BLOCK);
    e.set_tracks(tracks);
    if sidechain {
        let r = e
            .tracks()
            .iter()
            .position(|t| t.box_id() == id(12))
            .unwrap();
        e.tracks_mut()[r].set_sidechain_source(0, id(6), SendTap::PreFader);
    }
    e.set_render_threads(threads, None);
    e
}

fn engine(threads: usize) -> Engine {
    engine_on(tangle(), true, threads)
}

fn bounce(e: &mut Engine) -> AudioBuffer {
    let opts = Options {
        from: 0,
        to: (BLOCKS * BLOCK) as i64,
        tail: 0,
        track_index: -1,
    };
    render(e, &opts, &mut |_| true).expect("renders").audio
}

/// The first sample where `a` and `b` differ in their bits, with both values; none when equal.
fn first_difference(a: &AudioBuffer, b: &AudioBuffer) -> Option<(usize, usize, f32, f32)> {
    assert_eq!(
        (a.num_channels(), a.num_samples()),
        (b.num_channels(), b.num_samples())
    );
    (0..a.num_channels()).find_map(|c| {
        a.channel(c)
            .iter()
            .zip(b.channel(c))
            .position(|(x, y)| x.to_bits() != y.to_bits())
            .map(|i| (c, i, a.channel(c)[i], b.channel(c)[i]))
    })
}

#[test]
fn the_tangles_sidechain_is_heard() {
    let mut with = engine(1);
    let mut without = engine_on(tangle(), false, 1);
    assert!(
        first_difference(&bounce(&mut with), &bounce(&mut without)).is_some(),
        "the return plays its sidechain feed"
    );
}

#[test]
fn a_tangle_of_routing_sounds_the_same_on_one_thread_and_on_several() {
    let mut serial = engine(1);
    let reference = bounce(&mut serial);
    assert_eq!(
        serial.parallel_blocks(),
        0,
        "one thread never shares a block"
    );
    let peak = reference
        .channel(0)
        .iter()
        .fold(0.0f32, |m, v| m.max(v.abs()));
    assert!(peak > 0.1, "the tangle sounds: peak {peak}");
    for threads in [2, 3, 4, 8] {
        let mut e = engine(threads);
        let got = bounce(&mut e);
        assert_eq!(
            first_difference(&reference, &got),
            None,
            "{threads} threads: (channel, sample, one thread, {threads} threads)"
        );
        assert!(
            e.parallel_blocks() >= BLOCKS as u64,
            "{threads} threads: {} of at least {BLOCKS} blocks shared",
            e.parallel_blocks()
        );
    }
}

#[test]
fn a_freeze_tap_on_several_threads_captures_what_one_thread_does() {
    let capture = |threads: usize| {
        let mut e = engine(threads);
        let t = e.tracks().iter().position(|t| t.box_id() == id(4)).unwrap();
        let (audio, start) = render_freeze(
            &mut e,
            t,
            0,
            (BLOCKS * BLOCK) as i64,
            BLOCK as i64,
            &mut |_| true,
        )
        .expect("renders")
        .expect("it sounds");
        (audio, start, e.parallel_blocks())
    };
    let (one, start, _) = capture(1);
    let (four, start4, shared) = capture(4);
    assert_eq!(start, start4, "the same start");
    assert_eq!(first_difference(&one, &four), None, "the same capture");
    assert!(shared > 0, "the freeze ran on the pool: {shared} blocks");
}

#[test]
fn the_pool_is_given_back_and_one_thread_is_the_serial_path_again() {
    let mut e = engine(4);
    assert_eq!(e.render_threads(), 4);
    let four = bounce(&mut e);
    e.set_render_threads(1, None);
    assert_eq!(e.render_threads(), 1);
    let before = e.parallel_blocks();
    let one = bounce(&mut e);
    assert_eq!(
        e.parallel_blocks(),
        before,
        "no block shared after going back to one"
    );
    assert_eq!(first_difference(&four, &one), None);
}
