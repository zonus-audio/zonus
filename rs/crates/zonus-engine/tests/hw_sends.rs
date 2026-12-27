//! A track's hardware sends and its named input bus, live (C++ `Project::resolveHwSends` and
//! `resolveInputRouting` against this machine's busses, the sends played by `AudioEngineRender`
//! into the combined outputs): ported from `Tests_Routing` "[hardware output routing]",
//! `Tests_AudioSettingsBusses` "[device binding routing]" and `Tests_MultichannelTracks`'
//! four-channel bus.

use std::sync::Arc;

use zonus_box::Uuid;
use zonus_engine::engine::Engine;
use zonus_engine::live_callback::{EngineHandle, split};
use zonus_engine::transport::Transport;
use zonus_io_api::fake::{FakeAudioBackend, FakeDevice};
use zonus_io_api::{AudioBackend, AudioStream, DeviceId, StreamConfig};
use zonus_model::bus_bindings::BusBindings;
use zonus_model::project::{Project, SendChannels};

use crate::devices_fixture::{BLOCK, FakeFactory, SR, project};

struct Rig {
    backend: FakeAudioBackend,
    dev: DeviceId,
    _stream: Box<dyn AudioStream>,
    handle: EngineHandle,
}

/// The engine on an eight-output device, the master on its first pair.
fn rig() -> Rig {
    let device = FakeDevice::interface("eight", 0, 8);
    let dev = device.info.id.clone();
    let backend = FakeAudioBackend::new(vec![device]);
    let (cb, mut handle) = split(Engine::new(Arc::new(Transport::new())));
    handle.set_device_factory(Some(Box::new(FakeFactory::default())));
    let config = StreamConfig {
        sample_rate: SR as u32,
        buffer_frames: BLOCK as u32,
        input_channels: vec![],
        output_channels: (0..8).collect(),
    };
    let mut stream = backend.open(&dev, &config, Box::new(cb)).unwrap();
    stream.start().unwrap();
    Rig {
        backend,
        dev,
        _stream: stream,
        handle,
    }
}

impl Rig {
    /// The peak of every output over the second of two blocks played from the start, after a
    /// rebuild: the first carries the de-clicker's seam from whatever played before.
    fn outs(&mut self, p: &mut Project) -> Vec<f32> {
        self.handle.rebuild(p).unwrap();
        self.handle.transport().set_position(0);
        self.handle.transport().play();
        self.backend.pump(&self.dev, 2);
        self.handle.collect();
        (0..8)
            .map(|c| {
                let out = self.backend.take_output(&self.dev, c);
                out[out.len() - BLOCK..]
                    .iter()
                    .fold(0.0f32, |m, v| m.max(v.abs()))
            })
            .collect()
    }
}

fn bindings(outputs: &[(&str, &[i32])]) -> BusBindings {
    BusBindings {
        inputs: Vec::new(),
        outputs: outputs
            .iter()
            .map(|(n, c)| (n.to_string(), c.to_vec()))
            .collect(),
    }
}

/// The fixture's track (a 0.5 DC clip, both sides) with the "Cue" bus on outputs 3/4.
fn cue_project(name: &str) -> (Project, Uuid) {
    let (mut p, t) = project(name);
    p.set_bus_bindings(bindings(&[("Cue", &[2, 3])]));
    (p, t)
}

#[test]
fn a_hardware_send_routes_the_track_to_its_bus() {
    let mut r = rig();
    let (mut p, t) = cue_project("hw-route");
    let o = r.outs(&mut p);
    assert!(
        o[0] > 0.3 && o[2] < 1e-4 && o[3] < 1e-4,
        "no hardware send: the master on 1/2, silence on 3/4: {o:?}"
    );

    assert_eq!(
        p.add_hw_send(t, "Cue", 1.0, false, 0.0, SendChannels::default()),
        0
    );
    let o = r.outs(&mut p);
    assert!(
        (o[2] - 0.5).abs() < 1e-3 && (o[3] - 0.5).abs() < 1e-3,
        "the hardware send plays the track on its bus, at unity: {o:?}"
    );
    assert!(
        o[0] > 0.3,
        "and adds to the master, which still has it: {o:?}"
    );

    p.set_master_send(t, false);
    let o = r.outs(&mut p);
    assert!(
        o[2] > 0.3 && o[0] < 1e-4,
        "master send off: only the hardware output has it: {o:?}"
    );

    p.set_hw_send_mute(t, 0, true);
    let o = r.outs(&mut p);
    assert!(
        o[2] < 1e-4 && o[3] < 1e-4,
        "a muted hardware send is silent: {o:?}"
    );
}

#[test]
fn a_pre_fader_hardware_send_does_not_follow_the_fader() {
    let mut r = rig();
    let (mut p, t) = cue_project("hw-pre");
    p.add_hw_send(t, "Cue", 0.5, true, 0.0, SendChannels::default());
    p.set_track_gain(t, 0.0);
    let o = r.outs(&mut p);
    assert!(
        (o[2] - 0.25).abs() < 1e-3,
        "the fader down, the cue still at the send's 0.5 of 0.5: {o:?}"
    );
    assert!(o[0] < 1e-4, "while the master hears the fader: {o:?}");
}

#[test]
fn a_hardware_send_pans_and_folds_onto_a_mono_bus() {
    let mut r = rig();
    let (mut p, t) = project("hw-shapes");
    p.set_bus_bindings(bindings(&[("Cue", &[2, 3]), ("Mono", &[5])]));
    p.add_hw_send(t, "Cue", 1.0, false, -1.0, SendChannels::default());
    p.add_hw_send(t, "Mono", 1.0, false, 0.0, SendChannels::default());
    p.set_master_send(t, false);
    let o = r.outs(&mut p);
    assert!(o[2] > 0.3 && o[3] < 1e-4, "hard left on the pair: {o:?}");
    assert!(
        (o[5] - 0.5).abs() < 1e-3,
        "the pair folded into the mono bus at half each: {o:?}"
    );
}

#[test]
fn an_unbound_bus_is_silent_and_never_falls_back_to_the_first_pair() {
    let mut r = rig();
    let (mut p, t) = project("hw-unbound");
    p.set_bus_bindings(bindings(&[("Cue", &[-1, -1])]));
    p.add_hw_send(t, "Cue", 1.0, false, 0.0, SendChannels::default());
    p.add_hw_send(t, "Ghost", 1.0, false, 0.0, SendChannels::default());
    p.set_master_send(t, false);
    let o = r.outs(&mut p);
    assert!(
        o.iter().all(|v| *v < 1e-4),
        "an unbound and a missing bus reach no output: {o:?}"
    );
}

#[test]
fn a_named_input_bus_resolves_to_its_channels() {
    let (mut p, t) = project("input-bus");
    p.set_track_input_bus(t, "Vox");
    let mut b = BusBindings::default();
    b.inputs.push(("Vox".into(), vec![5]));
    p.set_bus_bindings(b);
    let mut r = rig();
    r.handle.rebuild(&mut p).unwrap();
    let params = Arc::clone(r.handle.track_params(t).unwrap());
    assert_eq!(params.input_source_for(0), 5, "the bound bus's channel");

    let mut gone = BusBindings::default();
    gone.inputs.push(("Vox".into(), vec![-1]));
    p.set_bus_bindings(gone);
    r.handle.rebuild(&mut p).unwrap();
    let params = Arc::clone(r.handle.track_params(t).unwrap());
    assert_eq!(
        params.input_count(),
        0,
        "unbound: the default, as C++ (kept, an empty slot)"
    );
}

/// Every output's peak over both blocks of a play from the start (the click is at its very
/// start).
fn peaks_from_the_start(r: &mut Rig, p: &mut Project) -> Vec<f32> {
    r.handle.rebuild(p).unwrap();
    r.handle.transport().set_position(0);
    r.handle.transport().play();
    r.backend.pump(&r.dev, 2);
    r.handle.collect();
    (0..8)
        .map(|c| {
            r.backend
                .take_output(&r.dev, c)
                .iter()
                .fold(0.0f32, |m, v| m.max(v.abs()))
        })
        .collect()
}

#[test]
fn the_click_leaves_on_its_own_bus_when_it_has_one() {
    let mut r = rig();
    let (mut p, t) = project("click-bus");
    p.set_master_send(t, false); // only the click on the master's pair
    r.handle.metronome_settings().set_enabled(true);
    r.handle.metronome_settings().set_run_during(true, true);
    let o = peaks_from_the_start(&mut r, &mut p);
    assert!(
        o[0] > 0.01 && o[6] < 1e-6,
        "in the monitor mix by default: {o:?}"
    );

    // A fresh engine: the first's de-clicker would carry its click into this one's first samples.
    let mut r = rig();
    r.handle.metronome_settings().set_enabled(true);
    r.handle.metronome_settings().set_run_during(true, true);
    r.handle.live().set_click_outputs(6, 7);
    let o = peaks_from_the_start(&mut r, &mut p);
    assert!(
        o[6] > 0.01 && o[7] > 0.01 && o[0] < 1e-6 && o[1] < 1e-6,
        "on its bus, and not in the mix: {o:?}"
    );
}

#[test]
fn a_four_channel_track_sends_each_channel_to_its_bus_channel() {
    let dir = std::env::temp_dir().join(format!("zonus-hw-quad-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("quad.wav");
    let tag = |c: usize| 0.1 * (c + 1) as f32;
    let chans: Vec<Vec<f32>> = (0..4).map(|c| vec![tag(c); 4 * BLOCK]).collect();
    let views: Vec<&[f32]> = chans.iter().map(Vec::as_slice).collect();
    let spec = zonus_wav::WavSpec {
        channels: 4,
        sample_rate: SR as u32,
        format: zonus_wav::SampleFormat::Float32,
    };
    zonus_wav::write_file(&path, spec, None, &views).unwrap();
    let mut p = Project::new();
    p.set_sample_rate(SR);
    let t = p.add_track("Quad", Uuid::nil());
    p.set_track_channels(t, 4);
    let input = zonus_model::project::ClipInput {
        name: "quad".into(),
        length: 4 * BLOCK as i64,
        source_rate: SR,
        media: path.to_string_lossy().into_owned(),
        ..Default::default()
    };
    p.add_clip(t, &input, "");
    p.ensure_master_track();
    p.set_bus_bindings(bindings(&[("Quad out", &[4, 5, 6, 7])]));
    p.add_hw_send(t, "Quad out", 1.0, false, 0.0, SendChannels::default());
    p.set_master_send(t, false);
    let mut r = rig();
    let o = r.outs(&mut p);
    for c in 0..4 {
        assert!(
            (o[4 + c] - tag(c)).abs() < 1e-3,
            "channel {} on output {}: {o:?}",
            c + 1,
            5 + c
        );
    }
}

#[test]
fn a_hardware_send_allocates_nothing_on_the_audio_thread() {
    use zonus_engine::rt_guard::thread_violations;
    let mut r = rig();
    let (mut p, t) = cue_project("hw-alloc");
    p.add_hw_send(t, "Cue", 1.0, false, 0.0, SendChannels::default());
    r.handle.rebuild(&mut p).unwrap();
    r.handle.transport().play();
    r.backend.pump(&r.dev, 2); // the first blocks, before counting
    let before = thread_violations();
    r.backend.pump(&r.dev, 8);
    assert_eq!(
        thread_violations() - before,
        0,
        "the audio thread allocated"
    );
}

#[test]
fn a_hardware_send_past_the_devices_outputs_plays_on_a_satellite() {
    let main = FakeDevice::interface("main", 0, 2);
    let sat = FakeDevice::interface("satout", 0, 2);
    let (dm, ds) = (main.info.id.clone(), sat.info.id.clone());
    let backend = FakeAudioBackend::new(vec![main, sat]);
    let (cb, mut handle) = split(Engine::new(Arc::new(Transport::new())));
    let config = StreamConfig {
        sample_rate: SR as u32,
        buffer_frames: BLOCK as u32,
        input_channels: vec![],
        output_channels: vec![0, 1],
    };
    let mut stream = backend.open(&dm, &config, Box::new(cb)).unwrap();
    stream.start().unwrap();
    let failed = handle
        .open_satellite_outputs(&backend, &[(ds.clone(), BLOCK as u32)])
        .unwrap();
    assert!(failed.is_empty(), "{failed:?}");

    // Combined outputs 3/4: past the main device's pair, the satellite's own.
    let (mut p, t) = project("hw-sat");
    p.set_bus_bindings(bindings(&[("Phones", &[2, 3])]));
    p.add_hw_send(t, "Phones", 1.0, false, 0.0, SendChannels::default());
    p.set_master_send(t, false);
    handle.rebuild(&mut p).unwrap();
    handle.transport().play();
    // Inside the fixture's clip (sixteen blocks), the bridge's fill (two blocks) behind.
    for _ in 0..12 {
        backend.pump(&dm, 1);
        backend.pump(&ds, 1);
    }
    handle.collect();
    let main_out = backend.take_output(&dm, 0);
    let sat_out = backend.take_output(&ds, 0);
    let tail = &sat_out[sat_out.len() - BLOCK..];
    assert!(
        main_out.iter().all(|v| v.abs() < 1e-6),
        "nothing on the main device"
    );
    assert!(
        tail.iter().all(|v| (v - 0.5).abs() < 1e-3),
        "the satellite plays the send: {}",
        tail[0]
    );
}

#[test]
fn a_hardware_send_dragged_live_is_heard_at_once() {
    let mut r = rig();
    let (mut p, t) = cue_project("hw-live");
    p.add_hw_send(t, "Cue", 1.0, false, 0.0, SendChannels::default());
    let o = r.outs(&mut p);
    assert!((o[2] - 0.5).abs() < 1e-3, "at the box's gain: {o:?}");
    assert!(r.handle.set_hw_send_gain_live(t, 0, 0.5));
    assert!(!r.handle.set_hw_send_gain_live(t, 3, 0.5), "no such send");
    r.backend.pump(&r.dev, 1);
    let cue = r.backend.take_output(&r.dev, 2);
    let tail = &cue[cue.len() - BLOCK..];
    assert!(
        tail.iter().all(|v| (v - 0.25).abs() < 1e-3),
        "the next block at the dragged 0.5: {}",
        tail[0]
    );
    let o = r.outs(&mut p);
    assert!(
        (o[2] - 0.5).abs() < 1e-3,
        "a rebuild plays the box again: {o:?}"
    );
}

/// What the app's lost-channels marker (C++ `routes::lostChannels`) reads off the playing track:
/// each hardware send's resolved width -- 0 for an unbound or a missing bus -- and each clip's
/// name and output width, which `outputs_not_reached` measures against the track's.
#[test]
fn a_playing_tracks_infos_carry_its_clip_and_hardware_send_widths() {
    use zonus_engine::audio_clip::AudioClip;
    let (mut p, t) = project("hw-infos");
    p.set_bus_bindings(bindings(&[("Cue", &[2, 3]), ("Off", &[-1, -1])]));
    for bus in ["Cue", "Ghost", "Off"] {
        p.add_hw_send(t, bus, 1.0, false, 0.0, SendChannels::default());
    }
    let mut r = rig();
    r.handle.rebuild(&mut p).unwrap();
    let info = r
        .handle
        .track_infos()
        .iter()
        .find(|i| i.box_id == t)
        .expect("the track plays");
    assert_eq!(
        info.hw_send_outputs,
        vec![2, 0, 0],
        "bound, missing, unbound"
    );
    let clip = p.clip_ids(t)[0];
    let name = p
        .graph()
        .get_box(clip)
        .unwrap()
        .get(zonus_model::schema::key::NAME)
        .to_text();
    assert_eq!(info.clip_outputs, vec![(name, 2)], "the stereo DC clip");

    let lost =
        [(2, 2), (2, 1), (6, 2), (1, 1), (6, 8)].map(|(o, w)| AudioClip::outputs_not_reached(o, w));
    assert_eq!(
        lost,
        [0, 1, 4, 0, 0],
        "stereo on 2 and on 1, six on 2, mono on 1 (the first pair), six on 8"
    );
}
