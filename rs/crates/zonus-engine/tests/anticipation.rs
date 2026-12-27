//! Anticipative processing on the fake device: chains
//! rendered ahead play bit for bit what the callback renders, the fader, pan, mute and sends of a
//! track rendered ahead act in the block they are moved in, a loop's wrap and a locate keep it so,
//! what needs a track live takes it back within a block, a new stage takes the tracks back, and
//! nothing allocates on any thread.

use std::sync::Arc;

use zonus_box::Uuid;
use zonus_engine::audio_clip::AudioClip;
use zonus_engine::automation::{
    AutomationBinding, AutomationCurve, AutomationPoint, ParamScale, Target,
};
use zonus_engine::engine::Engine;
use zonus_engine::fx_graph::{FxDevice, FxDeviceInfo};
use zonus_engine::live_callback::{EngineHandle, split};
use zonus_engine::track::{Send, SendTap, Track};
use zonus_engine::transport::Transport;
use zonus_io_api::fake::{FakeAudioBackend, FakeDevice};
use zonus_io_api::{AudioBackend, AudioStream, DeviceId, StreamConfig};
use zonus_plugin_api::fake::{FakeGain, GAIN};
use zonus_plugin_api::{
    AudioPort, AudioPortLayout, NotePorts, PluginInstance, PluginProcessor, ProcessIo, ProcessSpec,
    ProcessStatus,
};

const SR: u32 = 48000;
pub(crate) const BLOCK: usize = 256;
const BLOCKS: usize = 48;

pub(crate) fn id(n: u128) -> Uuid {
    Uuid::from_u128(n)
}

/// A one-pole low-pass: what it outputs depends on every block before, so a block rendered twice,
/// skipped or out of order shows.
struct Smooth([f32; 2]);
impl PluginProcessor for Smooth {
    fn process(&mut self, io: &mut ProcessIo<'_>) -> ProcessStatus {
        for ch in 0..io.outputs[0].channels.len().min(2) {
            for i in 0..io.frames {
                self.0[ch] += 0.05 * (io.inputs[0].channels[ch][i] - self.0[ch]);
                io.outputs[0].channels[ch][i] = self.0[ch];
            }
        }
        ProcessStatus::Continue
    }
    fn reset(&mut self) {
        self.0 = [0.0; 2];
    }
}

/// Its input, halved: a device with no memory.
struct Half;
impl PluginProcessor for Half {
    fn process(&mut self, io: &mut ProcessIo<'_>) -> ProcessStatus {
        for ch in 0..io.outputs[0].channels.len() {
            for i in 0..io.frames {
                io.outputs[0].channels[ch][i] = 0.5 * io.inputs[0].channels[ch][i];
            }
        }
        ProcessStatus::Continue
    }
    fn reset(&mut self) {}
}

pub(crate) fn device(processor: Box<dyn PluginProcessor>) -> FxDevice {
    let port = AudioPort {
        name: "p".into(),
        channels: 2,
        main: true,
        sidechain: false,
    };
    FxDevice {
        processor,
        info: FxDeviceInfo {
            name: "d".into(),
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

pub(crate) fn master() -> Track {
    let mut m = Track::new(0, "Master");
    m.set_master(true);
    m.set_box_id(id(100));
    m
}

/// A track playing a ramp of its own period, so each track's samples are told apart.
pub(crate) fn ramp(n: i32, len: usize) -> Track {
    let mut t = Track::new(n, format!("T{n}"));
    t.set_box_id(id(n as u128));
    let period = 997 + 211 * n as usize;
    let a: Vec<f32> = (0..len)
        .map(|i| (i % period) as f32 / period as f32 - 0.5)
        .collect();
    t.add_clip(AudioClip::from_channels("ramp", vec![a.clone(), a], 0));
    t
}

/// The master; T1 through a low-pass (rendered ahead); T2 halved and sending to T3 (rendered
/// ahead: T3 receives, so T3 is live); T4 with no device (live: nothing to move).
fn project(stateful: bool) -> Vec<Track> {
    let len = (BLOCKS + 8) * BLOCK;
    let mut t1 = ramp(1, len);
    let chain: Box<dyn PluginProcessor> = if stateful {
        Box::new(Smooth([0.0; 2]))
    } else {
        Box::new(Half)
    };
    t1.add_effect(device(chain), id(901));
    t1.params().set_gain(0.7);
    let mut t2 = ramp(2, len);
    t2.add_effect(device(Box::new(Half)), id(902));
    t2.set_sends(vec![Send {
        target: id(3),
        gain: 0.5,
        tap: SendTap::PostFader,
        ..Send::default()
    }]);
    let mut t3 = Track::new(3, "Return");
    t3.set_box_id(id(3));
    t3.add_effect(device(Box::new(Half)), id(903));
    let t4 = ramp(4, len);
    vec![master(), t1, t2, t3, t4]
}

pub(crate) struct Rig {
    backend: FakeAudioBackend,
    dev: DeviceId,
    _stream: Box<dyn AudioStream>,
    pub(crate) handle: EngineHandle,
}

/// The engine on the fake device with `tracks` handed over as a build hands them, rendered
/// `lookahead_ms` ahead (0: never).
pub(crate) fn rig(tracks: Vec<Track>, lookahead_ms: u32) -> Rig {
    let device = FakeDevice::interface("fake", 2, 2);
    let dev = device.info.id.clone();
    let backend = FakeAudioBackend::new(vec![device]);
    let mut e = Engine::new(Arc::new(Transport::new()));
    e.prepare(f64::from(SR), BLOCK);
    e.set_tracks(vec![master()]);
    let (cb, mut handle) = split(e);
    let config = StreamConfig {
        sample_rate: SR,
        buffer_frames: BLOCK as u32,
        input_channels: vec![],
        output_channels: vec![0, 1],
    };
    let mut stream = backend.open(&dev, &config, Box::new(cb)).expect("opens");
    stream.start().expect("starts");
    let setup = Some(handle.realtime_setup(stream.realtime_context()));
    handle
        .set_anticipation(lookahead_ms, 2, setup)
        .expect("handed over");
    // The fake device has no deadline, and the machine is shared with the other tests: a block
    // late on a loaded machine is not what these tests ask about (the late count says when it
    // happens).
    handle.live().set_anticipation_patience(400);
    handle.set_tracks(tracks).expect("handed over");
    Rig {
        backend,
        dev,
        _stream: stream,
        handle,
    }
}

impl Rig {
    pub(crate) fn pump(&self, blocks: usize) {
        assert_eq!(self.backend.pump(&self.dev, blocks), blocks);
    }
    pub(crate) fn outs(&self) -> [Vec<f32>; 2] {
        [0, 1].map(|ch| self.backend.take_output(&self.dev, ch))
    }
    /// Per track (by box id), whether it is rendered ahead now, and its late blocks so far.
    fn ahead(&self) -> Seen {
        self.handle
            .live()
            .perf()
            .snapshot()
            .tracks
            .iter()
            .map(|t| (t.box_id, t.ahead, t.late))
            .collect()
    }
    pub(crate) fn is_ahead(&self, track: u128) -> bool {
        self.ahead().iter().any(|(b, a, _)| *b == id(track) && *a)
    }
}

/// Per track (by box id): whether it ran ahead, and its late blocks.
type Seen = Vec<(Uuid, bool, u64)>;

/// `BLOCKS` blocks from the start, `script(block, handle)` before each; the output, and the
/// tracks found rendered ahead along the way with their late blocks.
fn play(
    tracks: Vec<Track>,
    lookahead_ms: u32,
    script: &dyn Fn(usize, &Rig),
) -> ([Vec<f32>; 2], Seen) {
    let r = rig(tracks, lookahead_ms);
    r.handle.transport().play();
    let mut seen: Seen = Vec::new();
    for b in 0..BLOCKS {
        script(b, &r);
        r.pump(1);
        for (t, ahead, late) in r.ahead() {
            match seen.iter_mut().find(|(s, _, _)| *s == t) {
                Some(s) => {
                    s.1 |= ahead;
                    s.2 += late;
                }
                None => seen.push((t, ahead, late)),
            }
        }
    }
    (r.outs(), seen)
}

fn first_difference(a: &[Vec<f32>; 2], b: &[Vec<f32>; 2]) -> Option<(usize, usize, f32, f32)> {
    (0..2).find_map(|ch| {
        a[ch]
            .iter()
            .zip(&b[ch])
            .position(|(x, y)| x.to_bits() != y.to_bits())
            .map(|i| (ch, i, a[ch][i], b[ch][i]))
    })
}

/// The mixer moves while the chains render ahead: T1's fader, T2's pan and send, T1's mute.
fn mixer_moves(block: usize, r: &Rig) {
    let p = |box_id: u128| Arc::clone(r.handle.track_params(id(box_id)).expect("the track"));
    match block {
        10 => p(1).set_gain(0.2),
        16 => p(2).set_pan(-0.6),
        22 => {
            p(2).set_send_gain_live(0, 0.1);
        }
        28 => p(1).set_muted(true),
        34 => p(1).set_muted(false),
        _ => {}
    }
}

#[test]
fn chains_rendered_ahead_play_bit_for_bit_and_the_mixer_acts_at_once() {
    let _alone = super::realtime::ON_PURPOSE
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    let (live, _) = play(project(true), 0, &mixer_moves);
    let before = zonus_engine::rt_guard::violations();
    let (ahead, seen) = play(project(true), 100, &mixer_moves);
    let rt = zonus_engine::rt_guard::violations() - before;
    assert!(live[0].iter().any(|s| *s != 0.0), "it plays");
    assert_eq!(
        first_difference(&live, &ahead),
        None,
        "(channel, sample, live, ahead) where the anticipated render differs"
    );
    let state = |track: u128| seen.iter().find(|(t, _, _)| *t == id(track)).copied();
    assert_eq!(state(1).map(|s| s.1), Some(true), "T1 ran ahead: {seen:?}");
    assert_eq!(state(2).map(|s| s.1), Some(true), "T2 ran ahead: {seen:?}");
    assert_eq!(
        state(3).map(|s| s.1),
        Some(false),
        "T3 receives a send: {seen:?}"
    );
    assert_eq!(
        state(4).map(|s| s.1),
        Some(false),
        "T4 has no device: {seen:?}"
    );
    let late: u64 = seen.iter().map(|s| s.2).sum();
    assert_eq!(late, 0, "blocks not ready in time: {seen:?}");
    assert_eq!(rt, 0, "allocations on a thread marked real-time");
}

#[test]
fn a_loops_wrap_is_rendered_ahead_as_the_callback_plays_it() {
    let looped = |block: usize, r: &Rig| {
        if block == 0 {
            // Seven and a half blocks: the wrap falls inside a block.
            r.handle
                .transport()
                .set_loop((3 * BLOCK) as i64, (10 * BLOCK + BLOCK / 2) as i64);
            r.handle.transport().set_loop_enabled(true);
        }
    };
    let (live, _) = play(project(true), 0, &looped);
    let (ahead, seen) = play(project(true), 100, &looped);
    assert_eq!(
        first_difference(&live, &ahead),
        None,
        "(channel, sample, live, ahead) where the looped render differs"
    );
    assert!(seen.iter().any(|s| s.0 == id(1) && s.1), "{seen:?}");
}

#[test]
fn a_locate_starts_the_rings_again_from_where_it_lands() {
    // A chain with no memory: what was rendered ahead past the locate leaves nothing behind.
    let locate = |block: usize, r: &Rig| {
        if block == 20 {
            r.handle.transport().set_position((5 * BLOCK + 17) as i64);
        }
    };
    let (live, _) = play(project(false), 0, &locate);
    let (ahead, seen) = play(project(false), 100, &locate);
    assert_eq!(
        first_difference(&live, &ahead),
        None,
        "(channel, sample, live, ahead) after the locate"
    );
    let late: u64 = seen.iter().map(|s| s.2).sum();
    assert_eq!(late, 0, "blocks not ready in time: {seen:?}");
}

#[test]
fn a_chain_bypass_switched_while_rendered_ahead_is_heard_as_live() {
    // The person's report (2026-10-26): the whole chain's bypass did nothing during playback. It is
    // a live parameter now; a track rendered ahead holds the other setting in its ring, so it is
    // taken back for a block and handed over again. A chain with no memory: bit for bit.
    let switch = |block: usize, r: &Rig| {
        let p = || Arc::clone(r.handle.track_params(id(1)).expect("T1"));
        match block {
            12 => p().set_fx_chain_bypassed(true),
            24 => p().set_fx_chain_bypassed(false),
            _ => {}
        }
    };
    let (live, _) = play(project(false), 0, &switch);
    let (none, _) = play(project(false), 0, &|_, _| {});
    let (ahead, seen) = play(project(false), 100, &switch);
    assert!(
        first_difference(&live, &none).is_some(),
        "the bypass is heard live"
    );
    assert_eq!(
        first_difference(&live, &ahead),
        None,
        "(channel, sample, live, ahead) where the anticipated render differs"
    );
    assert!(
        seen.iter().any(|s| s.0 == id(1) && s.1),
        "T1 ran ahead: {seen:?}"
    );
}

/// Its input, halved, after a millisecond's work: a chain the render-ahead side keeps only just
/// ahead of, so its ring always has room.
struct SlowHalf;
impl PluginProcessor for SlowHalf {
    fn process(&mut self, io: &mut ProcessIo<'_>) -> ProcessStatus {
        let until = std::time::Instant::now() + std::time::Duration::from_millis(1);
        while std::time::Instant::now() < until {
            std::hint::spin_loop();
        }
        Half.process(io)
    }
    fn reset(&mut self) {}
}

#[test]
fn a_bypass_the_render_ahead_side_rendered_past_still_crossfades_where_it_is_heard() {
    // The race behind a flaky run (2026-11-17): the render-ahead side read the switched bypass in a
    // block past the one the callback took the track back for, so the graph had already crossfaded
    // and the block heard switched without one. Forced here: the ring has room, and the switch is
    // given time to be rendered ahead before the block that hears it.
    let switch = |block: usize, r: &Rig| {
        let p = || Arc::clone(r.handle.track_params(id(1)).expect("T1"));
        let set = |on: bool| {
            p().set_fx_chain_bypassed(on);
            std::thread::sleep(std::time::Duration::from_millis(20));
        };
        match block {
            12 => set(true),
            24 => set(false),
            _ => {}
        }
    };
    let slow = || {
        let mut t1 = ramp(1, (BLOCKS + 8) * BLOCK);
        t1.add_effect(device(Box::new(SlowHalf)), id(901));
        vec![master(), t1]
    };
    let (live, _) = play(slow(), 0, &switch);
    let (ahead, seen) = play(slow(), 100, &switch);
    assert!(
        seen.iter().any(|s| s.0 == id(1) && s.1),
        "T1 ran ahead: {seen:?}"
    );
    assert_eq!(
        first_difference(&live, &ahead),
        None,
        "(channel, sample, live, ahead) where the switching block differs"
    );
}

#[test]
fn what_needs_a_track_live_takes_it_back_within_a_block() {
    let r = rig(project(true), 100);
    r.handle.transport().play();
    r.pump(4);
    assert!(r.is_ahead(1), "T1 runs ahead while it plays");
    let p = Arc::clone(r.handle.track_params(id(1)).expect("T1"));
    let cases: [(&str, &dyn Fn(bool)); 4] = [
        ("armed", &|on| p.set_armed(on)),
        ("monitoring", &|on| p.set_monitoring(on)),
        ("always live", &|on| p.set_always_live(on)),
        ("a device window open", &|on| p.set_editor_open(on)),
    ];
    for (what, set) in cases {
        set(true);
        r.pump(1);
        assert!(!r.is_ahead(1), "{what}: live from the next block");
        set(false);
        r.pump(1);
        assert!(r.is_ahead(1), "{what} no more: ahead again");
    }
    p.preview_note_on(60, 100, 1);
    r.pump(1);
    assert!(!r.is_ahead(1), "an audition plays: live");
    p.preview_note_off();
    r.pump(2);
    assert!(r.is_ahead(1), "the audition over and drained: ahead again");
    r.handle.transport().stop();
    r.pump(1);
    assert!(!r.is_ahead(1), "stopped, every track is live");
}

#[test]
fn a_new_stage_and_the_lookahead_off_take_the_tracks_back() {
    let mut r = rig(project(true), 100);
    r.handle.transport().play();
    r.pump(6);
    assert!(r.is_ahead(1));
    // The stage replaced while its chains run ahead: the old one comes back whole.
    r.handle.set_tracks(project(true)).expect("handed over");
    r.pump(6);
    r.handle.collect();
    assert!(r.is_ahead(1), "the new stage's T1 runs ahead");
    let out = r.outs();
    assert!(
        out[0][out[0].len() - BLOCK..].iter().any(|s| *s != 0.0),
        "and it plays"
    );
    // Off: the render-ahead side comes back and is joined here; every track renders live.
    r.handle.set_anticipation(0, 1, None).expect("handed over");
    r.pump(2);
    r.handle.collect();
    assert!(!r.is_ahead(1), "the lookahead off");
    let out = r.outs();
    assert!(out[0].iter().any(|s| *s != 0.0), "still plays");
}

fn lane(target: Target, points: &[(usize, f64)]) -> AutomationBinding {
    let pts = points
        .iter()
        .map(|(b, v)| AutomationPoint::new((*b * BLOCK) as i64, *v))
        .collect();
    AutomationBinding {
        target,
        curve: Arc::new(AutomationCurve::new(pts)),
    }
}

/// T5: a gain device whose parameter is automated (the chain's, resolved ahead), with its fader
/// and pan automated too (the mixer's, resolved where the block is heard).
fn automated_project() -> Vec<Track> {
    let mut v = project(true);
    let mut t5 = ramp(5, (BLOCKS + 8) * BLOCK);
    let mut inst = FakeGain::new();
    let spec = ProcessSpec {
        sample_rate: f64::from(SR),
        min_frames: 1,
        max_frames: BLOCK as u32,
    };
    let info = FxDeviceInfo::of(&inst);
    t5.add_effect(
        FxDevice {
            processor: inst.activate(&spec).unwrap(),
            info,
        },
        id(905),
    );
    t5.set_automation(vec![
        lane(
            Target::DeviceParam {
                tree: 0,
                device: 0,
                param: GAIN,
                scale: ParamScale::Plain,
            },
            &[(0, 1.0), (40, 0.1)],
        ),
        lane(Target::TrackGain, &[(0, 0.2), (20, 1.0), (40, 0.3)]),
        lane(Target::TrackPan, &[(0, -1.0), (40, 1.0)]),
    ]);
    v.push(t5);
    v
}

#[test]
fn a_chains_lanes_are_read_where_it_renders_and_the_mixers_where_it_is_heard() {
    let (live, _) = play(automated_project(), 0, &|_, _| {});
    let (ahead, seen) = play(automated_project(), 100, &|_, _| {});
    assert!(
        seen.iter().any(|s| s.0 == id(5) && s.1),
        "T5 ran ahead: {seen:?}"
    );
    assert_eq!(
        first_difference(&live, &ahead),
        None,
        "(channel, sample, live, ahead) with the lanes playing"
    );
}

#[test]
fn a_solo_silences_a_track_rendered_ahead_in_the_block_it_is_pressed() {
    // Chains with no memory, so the live engine's soloed-out tracks are silent too.
    let solo = |block: usize, r: &Rig| {
        let p = r.handle.track_params(id(4)).expect("T4");
        match block {
            12 => p.set_soloed(true),
            24 => p.set_soloed(false),
            _ => {}
        }
    };
    let (live, _) = play(project(false), 0, &solo);
    let (ahead, seen) = play(project(false), 100, &solo);
    assert!(seen.iter().any(|s| s.0 == id(1) && s.1), "{seen:?}");
    assert_eq!(
        first_difference(&live, &ahead),
        None,
        "(channel, sample, live, ahead) around the solo"
    );
}

/// Its input, after twenty blocks' length of work: a chain no render can keep up with.
struct Slow;
impl PluginProcessor for Slow {
    fn process(&mut self, io: &mut ProcessIo<'_>) -> ProcessStatus {
        let until = std::time::Instant::now()
            + std::time::Duration::from_secs_f64(20.0 * BLOCK as f64 / f64::from(SR));
        while std::time::Instant::now() < until {
            std::hint::spin_loop();
        }
        for ch in 0..io.outputs[0].channels.len() {
            io.outputs[0].channels[ch][..io.frames]
                .copy_from_slice(&io.inputs[0].channels[ch][..io.frames]);
        }
        ProcessStatus::Continue
    }
    fn reset(&mut self) {}
}

#[test]
fn a_block_not_ready_in_time_is_silence_and_counted_never_a_wait_past_it() {
    let mut t1 = ramp(1, (BLOCKS + 8) * BLOCK);
    t1.add_effect(device(Box::new(Slow)), id(901));
    let r = rig(vec![master(), t1], 100);
    r.handle.live().set_anticipation_patience(1);
    r.handle.transport().play();
    let started = std::time::Instant::now();
    r.pump(6);
    let took = started.elapsed();
    let late: u64 = r.ahead().iter().map(|s| s.2).sum();
    // Each block waits at most its own length (5.3 ms here), then plays on: waiting for the
    // chain, six blocks would take 640 ms.
    assert!(late >= 1, "the slow chain's blocks counted late: {late}");
    assert!(
        took < std::time::Duration::from_millis(300),
        "six blocks did not wait for the chain: {took:?}"
    );
}

/// The master and two device-free tracks: T5 plays a ramp through the real-time stretcher, warped
/// (so its input goes in 1024 frames at a time), T6 a plain ramp.
fn stretched_project() -> Vec<Track> {
    let len = (BLOCKS + 8) * BLOCK;
    let mut t5 = Track::new(5, "Stretched");
    t5.set_box_id(id(5));
    let a: Vec<f32> = (0..len).map(|i| (i % 1301) as f32 / 1301.0 - 0.5).collect();
    let mut clip = AudioClip::from_channels("stretched", vec![a.clone(), a], 0);
    let schedule = zonus_engine::warp_schedule::WarpSchedule {
        points: vec![
            zonus_engine::warp_schedule::Point { src: 0, dst: 0 },
            zonus_engine::warp_schedule::Point {
                src: 3000,
                dst: 3300,
            },
            zonus_engine::warp_schedule::Point {
                src: 7000,
                dst: 7100,
            },
        ],
        head_rate: 1.0,
        tail_rate: 1.04,
    };
    clip.set_realtime_stretch(&schedule, 0.0, false, f64::from(SR), BLOCK, false);
    assert!(
        clip.is_realtime_stretched(),
        "the clip streams through the stretcher"
    );
    t5.add_clip(clip);
    vec![master(), t5, ramp(6, len)]
}

#[test]
fn a_track_whose_clip_is_stretched_in_real_time_renders_ahead_bit_for_bit() {
    let _alone = super::realtime::ON_PURPOSE
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    // The stretched track's fader and pan move while its clip renders ahead.
    let moves = |block: usize, r: &Rig| {
        let p = || Arc::clone(r.handle.track_params(id(5)).expect("the track"));
        match block {
            12 => p().set_gain(0.3),
            20 => p().set_pan(0.5),
            _ => {}
        }
    };
    let (live, _) = play(stretched_project(), 0, &moves);
    let before = zonus_engine::rt_guard::violations();
    let (ahead, seen) = play(stretched_project(), 100, &moves);
    let rt = zonus_engine::rt_guard::violations() - before;
    assert!(live[0].iter().any(|s| *s != 0.0), "it plays");
    assert_eq!(
        first_difference(&live, &ahead),
        None,
        "(channel, sample, live, ahead) where the anticipated render differs"
    );
    let state = |track: u128| seen.iter().find(|(t, _, _)| *t == id(track)).map(|s| s.1);
    assert_eq!(
        state(5),
        Some(true),
        "the stretched track ran ahead: {seen:?}"
    );
    assert_eq!(state(6), Some(false), "a plain clip stays live: {seen:?}");
    let late: u64 = seen.iter().map(|s| s.2).sum();
    assert_eq!(late, 0, "blocks not ready in time: {seen:?}");
    assert_eq!(rt, 0, "allocations on a thread marked real-time");
}
