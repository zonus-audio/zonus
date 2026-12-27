//! The whole engine over a block, and offline: routing (parents, the master, sends, solo, VCA,
//! sidechains), bounce and freeze (the engine half of `Tests_Bounce` and `Tests_Freeze`; their
//! project half needs the runtime built from the model).

use std::sync::Arc;

use zonus_box::Uuid;
use zonus_engine::audio_clip::AudioClip;
use zonus_engine::buffer::AudioBuffer;
use zonus_engine::engine::Engine;
use zonus_engine::freeze::{SILENCE_THRESHOLD, render_freeze, sounding_span, trimmed};
use zonus_engine::fx_graph::{FxDevice, FxDeviceInfo};
use zonus_engine::offline_renderer::{
    FileRender, MemoryRender, Options, RenderSource, render, render_to_file,
};
use zonus_engine::track::{Send, SendTap, Track};
use zonus_engine::transport::Transport;
use zonus_media::source::make_ram_source;
use zonus_plugin_api::{
    AudioPort, AudioPortLayout, NotePorts, PluginProcessor, ProcessIo, ProcessStatus,
};

const SR: f64 = 48000.0;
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

fn dc_track(n: i32, v: f32, len: usize) -> Track {
    let mut t = Track::new(n, format!("T{n}"));
    t.set_box_id(id(n as u128));
    t.add_clip(AudioClip::from_channels("dc", vec![vec![v; len]; 2], 0));
    t
}

fn engine(tracks: Vec<Track>) -> Engine {
    let mut e = Engine::new(Arc::new(Transport::new()));
    e.prepare(SR, BLOCK);
    e.set_tracks(tracks);
    e
}

fn bounce(e: &mut Engine, blocks: usize) -> AudioBuffer {
    let opts = Options {
        from: 0,
        to: (blocks * BLOCK) as i64,
        tail: 0,
        track_index: -1,
    };
    let r = render(e, &opts, &mut |_| true).expect("renders");
    assert!(!r.cancelled);
    r.audio
}

fn worst(a: &AudioBuffer, b: &AudioBuffer) -> f32 {
    assert_eq!(
        (a.num_channels(), a.num_samples()),
        (b.num_channels(), b.num_samples())
    );
    (0..a.num_channels())
        .flat_map(|c| {
            a.channel(c)
                .iter()
                .zip(b.channel(c))
                .map(|(x, y)| (x - y).abs())
        })
        .fold(0.0, f32::max)
}

struct Ring([f32; 2]);

impl PluginProcessor for Ring {
    fn process(&mut self, io: &mut ProcessIo<'_>) -> ProcessStatus {
        for (ch, previous) in self.0.iter_mut().enumerate() {
            for i in 0..io.frames {
                *previous = io.inputs[0].channels[ch][i] + 0.999 * *previous;
                io.outputs[0].channels[ch][i] = *previous;
            }
        }
        ProcessStatus::Continue
    }

    fn reset(&mut self) {
        self.0 = [0.0; 2];
    }
}

#[test]
fn an_unaligned_range_is_the_exact_whole_render_slice_including_preroll_and_tail() {
    let mut track = dc_track(1, 0.125, 1);
    let stereo = AudioPort {
        name: "Stereo".into(),
        channels: 2,
        main: true,
        sidechain: false,
    };
    track.add_effect(
        FxDevice {
            processor: Box::new(Ring([0.0; 2])),
            info: FxDeviceInfo {
                name: "Ring".into(),
                ports: AudioPortLayout {
                    inputs: vec![stereo.clone()],
                    outputs: vec![stereo],
                },
                note_ports: NotePorts::default(),
                latency: 0,
                missing: false,
            },
        },
        Uuid::nil(),
    );
    let mut engine = engine(vec![master(), track]);
    let full = bounce(&mut engine, 4);
    let opts = Options {
        from: 547,
        to: 1500,
        tail: 119,
        ..Options::default()
    };
    let sliced = render(&mut engine, &opts, &mut |_| true).unwrap().audio;
    assert!(
        sliced.sample(0, 0) > 0.0,
        "the impulse was before the range"
    );
    let expected = AudioBuffer::from_channels(
        (0..2)
            .map(|ch| full.channel(ch)[547..1619].to_vec())
            .collect(),
    );
    assert_eq!(worst(&sliced, &expected), 0.0);
}

#[test]
fn mapped_stems_sum_to_the_master_and_the_track_tap_reads_after_its_own_fader() {
    let mut child = dc_track(1, 0.25, 4 * BLOCK);
    child.set_parent_box_id(id(3));
    child.params().set_gain(0.5);
    let mut folder = Track::new(3, "Folder");
    folder.set_box_id(id(3));
    folder.set_folder(true);
    folder.params().set_gain(0.5);
    let other = dc_track(2, 0.125, 4 * BLOCK);
    other.params().set_parent_mapping(0, 1, 1);
    let mut engine = engine(vec![master(), child, folder, other]);
    let dir = tempfile::tempdir().unwrap();
    let paths = [
        (RenderSource::Master, dir.path().join("mix.wav")),
        (RenderSource::Stem(2), dir.path().join("folder.wav")),
        (RenderSource::Stem(3), dir.path().join("other.wav")),
        (RenderSource::Track(1), dir.path().join("child.wav")),
    ];
    let opts = Options {
        from: 17,
        to: 3 * BLOCK as i64 + 9,
        ..Options::default()
    };
    let mut render = FileRender::begin_outputs(&mut engine, &opts, &paths, 32, false).unwrap();
    while !render.is_done() {
        render.step(&mut engine, 2).unwrap();
    }
    render.finish(&mut engine).unwrap();
    let waves = paths.map(|(_, path)| zonus_wav::read_file(path).unwrap().channels);
    let [mix, folder, other, child] = waves;
    assert_eq!(mix[0].len(), (opts.to - opts.from) as usize);
    for channel in 0..2 {
        for frame in 0..mix[channel].len() {
            assert_eq!(
                mix[channel][frame],
                folder[channel][frame] + other[channel][frame]
            );
        }
    }
    assert_eq!(child[0][BLOCK], 0.125);
    assert_eq!(folder[0][BLOCK], 0.0625);
    assert_eq!(other[0][BLOCK], 0.0);
    assert_eq!(other[1][BLOCK], 0.125);
}

#[test]
fn a_track_render_ignores_solo_and_a_stem_keeps_it() {
    let quiet = dc_track(1, 0.25, 4 * BLOCK);
    let soloed = dc_track(2, 0.125, 4 * BLOCK);
    soloed.params().set_soloed(true);
    let mut engine = engine(vec![master(), quiet, soloed]);
    let opts = Options {
        from: 0,
        to: 2 * BLOCK as i64,
        ..Options::default()
    };
    let mut capture = |source| {
        let mut render = MemoryRender::begin_at(&mut engine, &opts, source).unwrap();
        while !render.is_done() {
            render.step(&mut engine, 4).unwrap();
        }
        render.finish(&mut engine).audio
    };
    let track = capture(RenderSource::Track(1));
    assert_eq!(track.sample(0, BLOCK), 0.25, "solo elsewhere is monitoring");
    let stem = capture(RenderSource::Stem(1));
    assert_eq!(stem.sample(0, BLOCK), 0.0, "a stem is the mix");
    let mix = capture(RenderSource::Master);
    assert_eq!(mix.sample(0, BLOCK), 0.125, "the master keeps the solo");
}

#[test]
fn a_multi_file_render_rolls_back_if_a_destination_appears_before_publish() {
    let mut engine = engine(vec![master(), dc_track(1, 0.25, BLOCK)]);
    let dir = tempfile::tempdir().unwrap();
    let files = [
        (RenderSource::Track(1), dir.path().join("first.wav")),
        (RenderSource::Track(1), dir.path().join("later.wav")),
    ];
    let opts = Options {
        to: BLOCK as i64,
        ..Options::default()
    };
    let mut render = FileRender::begin_outputs(&mut engine, &opts, &files, 32, false).unwrap();
    render.step(&mut engine, 1).unwrap();
    std::fs::write(&files[1].1, b"existing").unwrap();
    assert!(render.finish(&mut engine).is_err());
    assert_eq!(std::fs::read(&files[1].1).unwrap(), b"existing");
    assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 1);
}

#[test]
fn a_bounce_is_the_mix_after_the_master_and_reproducible() {
    let mut e = engine(vec![
        master(),
        dc_track(1, 0.25, 8 * BLOCK),
        dc_track(2, 0.125, 8 * BLOCK),
    ]);
    let a = bounce(&mut e, 8);
    assert_eq!(
        a.num_samples(),
        8 * BLOCK,
        "the range asked for, the overshoot not kept"
    );
    assert_eq!(a.sample(0, 100), 0.375, "the tracks summed");
    let b = bounce(&mut e, 8);
    assert_eq!(
        worst(&a, &b),
        0.0,
        "a render starts from silence: twice is the same"
    );

    e.tracks()[0].params().set_gain(0.5);
    let half = bounce(&mut e, 4);
    assert!(
        (half.sample(0, BLOCK + 10) - 0.1875).abs() < 1e-7,
        "the master fader: {}",
        half.sample(0, BLOCK + 10)
    );
    assert!(
        !e.transport().is_playing() && e.transport().position() == 0,
        "the transport is put back"
    );

    let refused = render(
        &mut e,
        &Options {
            from: 0,
            to: 512,
            tail: 0,
            track_index: 0,
        },
        &mut |_| true,
    );
    assert!(
        refused.is_err(),
        "the master is bounced as the mix, not as a track"
    );
    assert!(
        render(&mut e, &Options::default(), &mut |_| true).is_err(),
        "an empty range"
    );
    assert!(
        render(
            &mut e,
            &Options {
                from: 0,
                to: 512,
                tail: 0,
                track_index: 9
            },
            &mut |_| true
        )
        .is_err()
    );
}

#[test]
fn folders_master_send_and_sends() {
    let mut folder = Track::new(3, "Bus");
    folder.set_box_id(id(3));
    folder.set_folder(true);
    folder.params().set_gain(0.5);
    let mut child = dc_track(1, 0.25, 8 * BLOCK);
    child.set_parent_box_id(id(3));
    let mut e = engine(vec![master(), child, folder]);
    let out = bounce(&mut e, 4);
    assert!(
        (out.sample(0, BLOCK + 5) - 0.125).abs() < 1e-7,
        "through the folder's fader"
    );

    let mut src = dc_track(1, 0.5, 8 * BLOCK);
    src.params().set_master_send(false);
    src.params().set_gain(0.0);
    src.set_sends(vec![
        Send {
            target: id(4),
            gain: 0.5,
            tap: SendTap::PreFader,
            ..Send::default()
        },
        Send {
            target: id(4),
            gain: 1.0,
            tap: SendTap::PostFader,
            ..Send::default()
        },
    ]);
    let mut aux = Track::new(4, "Aux");
    aux.set_box_id(id(4));
    let mut e = engine(vec![master(), aux, src]);
    let out = bounce(&mut e, 4);
    assert!(
        (out.sample(0, BLOCK + 5) - 0.25).abs() < 1e-7,
        "only the pre-fader send survives a closed fader: {}",
        out.sample(0, BLOCK + 5)
    );
}

#[test]
fn solo_folder_solo_and_solo_safe() {
    let mut e = engine(vec![
        master(),
        dc_track(1, 0.25, 8 * BLOCK),
        dc_track(2, 0.125, 8 * BLOCK),
    ]);
    e.tracks()[1].params().set_soloed(true);
    assert_eq!(
        bounce(&mut e, 2).sample(0, BLOCK),
        0.25,
        "the other track is silenced"
    );
    e.tracks()[2].params().set_solo_safe(true);
    assert_eq!(
        bounce(&mut e, 2).sample(0, BLOCK),
        0.375,
        "a solo-safe track is not"
    );

    let mut folder = Track::new(3, "Bus");
    folder.set_box_id(id(3));
    folder.params().set_soloed(true);
    let mut child = dc_track(1, 0.25, 8 * BLOCK);
    child.set_parent_box_id(id(3));
    let mut e = engine(vec![master(), child, folder, dc_track(2, 0.125, 8 * BLOCK)]);
    assert_eq!(
        bounce(&mut e, 2).sample(0, BLOCK),
        0.25,
        "a folder's solo reaches its child"
    );
}

/// Outputs its sidechain input: the feed made audible.
struct Listen;
impl PluginProcessor for Listen {
    fn process(&mut self, io: &mut ProcessIo<'_>) -> ProcessStatus {
        for ch in 0..io.outputs[0].channels.len() {
            for i in 0..io.frames {
                io.outputs[0].channels[ch][i] = io.inputs[1].channels.get(ch).map_or(0.0, |c| c[i]);
            }
        }
        ProcessStatus::Continue
    }
    fn reset(&mut self) {}
}

/// A track whose only device is [`Listen`]: it plays its sidechain input.
fn listening_reader() -> Track {
    let port = |sidechain: bool| AudioPort {
        name: "p".into(),
        channels: 2,
        main: !sidechain,
        sidechain,
    };
    let info = FxDeviceInfo {
        name: "listen".into(),
        ports: AudioPortLayout {
            inputs: vec![port(false), port(true)],
            outputs: vec![port(false)],
        },
        note_ports: NotePorts::default(),
        latency: 0,
        missing: false,
    };
    let mut reader = Track::new(5, "Reader");
    reader.set_box_id(id(5));
    reader.add_effect(
        FxDevice {
            processor: Box::new(Listen),
            info,
        },
        Uuid::nil(),
    );
    reader
}

#[test]
fn a_sidechain_is_fed_from_its_source() {
    let src = dc_track(1, 0.25, 8 * BLOCK);
    src.params().set_master_send(false);
    let mut e = engine(vec![master(), listening_reader(), src]);
    e.tracks_mut()[1].set_sidechain_source(0, id(1), SendTap::PreFader);
    let out = bounce(&mut e, 2);
    assert_eq!(
        out.sample(0, BLOCK),
        0.25,
        "the reader hears its source, which rendered first"
    );
}

/// A build wires the feeds on the tracks before they reach the engine (`build_with_devices`,
/// `EngineHandle::set_tracks_with_devices`), and the engine prepares them again: the source must
/// survive that. It did not (the 2026-11-24 device corpus found it: a gate, a ducker, an expander
/// and the rest of the sidechain devices heard silence through the app's path).
#[test]
fn a_sidechain_source_wired_before_the_tracks_reach_the_engine_survives_it() {
    let src = dc_track(1, 0.25, 8 * BLOCK);
    src.params().set_master_send(false);
    let mut reader = listening_reader();
    reader.set_sidechain_source(0, id(1), SendTap::PreFader);
    let mut e = engine(vec![master(), reader, src]);
    assert_eq!(
        e.tracks()[1].sidechain_source(0),
        id(1),
        "the source is still wired"
    );
    let out = bounce(&mut e, 2);
    assert_eq!(out.sample(0, BLOCK), 0.25, "and the reader hears it");
}

#[test]
fn freeze_taps_before_the_fader_and_plays_back_the_same() {
    let mut t = Track::new(1, "T");
    t.set_box_id(id(1));
    let mut audio = vec![0.0f32; 4 * BLOCK];
    audio[400..700].fill(0.5);
    t.add_clip(AudioClip::from_channels(
        "burst",
        vec![audio.clone(), audio],
        0,
    ));
    t.params().set_gain(0.25);
    let mut e = engine(vec![master(), t]);
    let (capture, start) = render_freeze(
        &mut e,
        1,
        0,
        (4 * BLOCK) as i64,
        2 * BLOCK as i64,
        &mut |_| true,
    )
    .expect("renders")
    .expect("it sounds");
    assert_eq!(
        (start, capture.num_samples(), capture.sample(0, 0)),
        (400, 300, 0.5),
        "trimmed, pre-fader"
    );

    let live = bounce(&mut e, 4);
    let t = &mut e.tracks_mut()[1];
    t.set_frozen_audio(Some(make_ram_source(capture.into_channels())), start);
    t.params().set_frozen_enabled(true);
    t.clips_mut().clear(); // the capture replaces them
    let frozen = bounce(&mut e, 4);
    assert_eq!(
        worst(&live, &frozen),
        0.0,
        "the frozen track sounds as it did live"
    );

    let silent = AudioBuffer::new(2, 100);
    assert!(
        trimmed(&silent, sounding_span(&silent, SILENCE_THRESHOLD)).is_none(),
        "nothing to freeze"
    );
}

#[test]
fn a_render_to_file_and_a_cancel() {
    let dir = std::env::temp_dir().join(format!("zonus-render-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let mut e = engine(vec![master(), dc_track(1, 0.25, 16 * BLOCK)]);
    let out = dir.join("mix.wav");
    let opts = Options {
        from: 0,
        to: (8 * BLOCK) as i64,
        tail: 0,
        track_index: -1,
    };
    render_to_file(&mut e, &opts, &out, 32, &mut |_| true).expect("written");
    let wav = zonus_wav::read_file(&out).expect("reads back");
    assert_eq!(
        (
            wav.channels.len(),
            wav.channels[0].len(),
            wav.info.spec.sample_rate
        ),
        (2, 8 * BLOCK, 48000)
    );
    assert_eq!(wav.channels[0][100], 0.25);

    let cancelled = dir.join("cancelled.wav");
    render_to_file(&mut e, &opts, &cancelled, 24, &mut |p| p < 0.5)
        .expect("a cancel is not an error");
    assert!(
        !cancelled.exists() && !dir.join("cancelled.zonus-render.tmp").exists(),
        "and writes nothing"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

/// The same render stepped by the app between redraws (C++ Export Audio on its `ProgressRunner`):
/// the same file as the one-shot render, the progress moving, the transport put back; a cancel half
/// way leaves whatever was at the target as it was and no temporary; a finish before the end is an
/// error that leaves nothing.
#[test]
fn a_stepped_file_render_is_the_one_shot_render_and_a_cancel_leaves_the_target_alone() {
    let dir = std::env::temp_dir().join(format!("zonus-render-steps-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let mut e = engine(vec![master(), dc_track(1, 0.25, 16 * BLOCK)]);
    let opts = Options {
        from: 0,
        to: (8 * BLOCK) as i64 + 100,
        tail: 0,
        track_index: -1,
    };
    let (once, stepped) = (dir.join("once.wav"), dir.join("stepped.wav"));
    render_to_file(&mut e, &opts, &once, 24, &mut |_| true).unwrap();

    e.transport().set_position(777);
    let mut r = FileRender::begin(&mut e, &opts, &stepped, 24).unwrap();
    let mut fractions = Vec::new();
    while !r.is_done() {
        fractions.push(r.step(&mut e, 3).unwrap());
    }
    assert_eq!(
        fractions.len(),
        3,
        "nine blocks, three a step: {fractions:?}"
    );
    assert!(fractions.windows(2).all(|w| w[0] < w[1]) && *fractions.last().unwrap() == 1.0);
    r.finish(&mut e).unwrap();
    assert_eq!(
        std::fs::read(&once).unwrap(),
        std::fs::read(&stepped).unwrap(),
        "the same file, byte for byte"
    );
    assert_eq!(e.transport().position(), 777, "the transport put back");

    let mut r = FileRender::begin(&mut e, &opts, &once, 16).unwrap();
    r.step(&mut e, 2).unwrap();
    r.cancel(&mut e);
    assert_eq!(
        std::fs::read(&once).unwrap(),
        std::fs::read(&stepped).unwrap(),
        "a cancel leaves the file at the target as it was"
    );
    assert!(
        !dir.join("once.zonus-render.tmp").exists(),
        "and no temporary"
    );

    let unfinished = dir.join("unfinished.wav");
    let r = FileRender::begin(&mut e, &opts, &unfinished, 32).unwrap();
    assert!(
        r.finish(&mut e).is_err() && !unfinished.exists(),
        "not done: an error, nothing written"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn the_click_is_never_bounced() {
    let mut e = engine(vec![master(), dc_track(1, 0.0, 8 * BLOCK)]);
    e.metronome_settings().set_enabled(true);
    let out = bounce(&mut e, 100);
    assert!(
        out.channel(0).iter().all(|v| *v == 0.0),
        "a bounce holds no click"
    );

    e.transport().play();
    e.process_block(BLOCK, None);
    assert!(
        e.mix().channel(0)[..BLOCK].iter().any(|v| v.abs() > 0.01),
        "live, the downbeat clicks"
    );
}
