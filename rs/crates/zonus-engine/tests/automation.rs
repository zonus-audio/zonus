//! Automation as the track plays it (the track-level half of `Tests_AutomationEngine`; its project
//! half needs the reconcile that turns lanes into bindings, and its render half the engine loop).
//! The signal is DC, so every output sample IS the gain applied to it.

use std::sync::Arc;

use zonus_box::Uuid;
use zonus_engine::audio_clip::AudioClip;
use zonus_engine::automation::{
    AutomationBinding, AutomationCurve, AutomationPoint, CcCapture, CcInput, Hold, LiveControl,
    ParamScale, Target, ValueRange,
};
use zonus_engine::buffer::AudioBuffer;
use zonus_engine::fx_graph::{FxDevice, FxDeviceInfo};
use zonus_engine::track::Track;
use zonus_engine::vca::resolve_vca_contribution;
use zonus_model::automation_curve::HOLD;
use zonus_plugin_api::fake::{FakeGain, GAIN};
use zonus_plugin_api::{Event, EventKind, EventList, PluginInstance, ProcessSpec};

const SR: f64 = 48000.0;
const BLOCK: usize = 512;
const DC: f32 = 0.5;

fn dc_track() -> Track {
    let mut t = Track::new(1, "DC");
    t.add_clip(AudioClip::from_channels(
        "dc",
        vec![vec![DC; 16 * BLOCK]; 2],
        0,
    ));
    t.prepare(SR, BLOCK);
    t
}

fn binding(target: Target, points: &[(i64, f64)]) -> AutomationBinding {
    let pts = points
        .iter()
        .map(|(p, v)| AutomationPoint::new(*p, *v))
        .collect();
    AutomationBinding {
        target,
        curve: Arc::new(AutomationCurve::new(pts)),
    }
}

/// `blocks` blocks from the start, resolved then processed; channel `ch` of each, end to end.
fn play(t: &mut Track, blocks: usize, ch: usize) -> Vec<f32> {
    let mut out = Vec::new();
    let mut midi = EventList::with_capacity(64);
    for b in 0..blocks {
        let start = (b * BLOCK) as i64;
        t.resolve_automation(start, BLOCK, false, true);
        let mut buf = AudioBuffer::new(2, BLOCK);
        t.process(&mut buf, BLOCK, &mut midi, start, true);
        out.extend_from_slice(buf.channel(ch));
    }
    out
}

fn near(a: f32, b: f32, tol: f32) -> bool {
    (a - b).abs() <= tol
}

fn worst_step(v: &[f32]) -> f32 {
    v.windows(2)
        .map(|w| (w[1] - w[0]).abs())
        .fold(0.0, f32::max)
}

#[test]
fn a_fade_written_as_two_points() {
    let mut t = dc_track();
    let flat = play(&mut t, 8, 0);
    assert!(near(flat[0], DC, 1e-6) && near(flat[4000], DC, 1e-6));
    let span = 8 * BLOCK as i64;
    t.set_automation(vec![binding(
        Target::TrackGain,
        &[(0, 1.0), (span - 1, 0.0)],
    )]);
    let faded = play(&mut t, 8, 0);
    assert!(near(faded[0], DC, 1e-3), "starts at unity: {}", faded[0]);
    assert!(
        near(faded[span as usize - 1], 0.0, 1e-3),
        "ends silent: {}",
        faded[span as usize - 1]
    );
    assert!(
        near(faded[span as usize / 2], DC * 0.5, 2e-3),
        "half way: {}",
        faded[span as usize / 2]
    );
    assert!(
        faded
            .windows(2)
            .take(span as usize - 1)
            .all(|w| w[1] <= w[0] + 1e-6),
        "monotonic"
    );
}

#[test]
fn the_block_is_exact_at_both_edges() {
    let mut t = dc_track();
    let span = 4 * BLOCK as i64;
    let b = binding(Target::TrackGain, &[(0, 1.0), (span, 0.0)]);
    let curve = Arc::clone(&b.curve);
    t.set_automation(vec![b]);
    let out = play(&mut t, 4, 0);
    let mut worst = 0.0f32;
    for blk in 0..4 {
        for i in [blk * BLOCK, blk * BLOCK + BLOCK - 1] {
            worst = worst.max((out[i] - DC * curve.value_at(i as i64) as f32).abs());
        }
    }
    assert!(
        worst < 1e-6,
        "every block starts and ends on the curve (worst {worst:e})"
    );
}

#[test]
fn the_envelope_overrides_and_never_overwrites() {
    let mut t = dc_track();
    t.params().set_gain(0.25);
    t.set_automation(vec![binding(Target::TrackGain, &[(0, 1.0)])]);
    let out = play(&mut t, 4, 0);
    assert!(near(out[BLOCK + 10], DC, 1e-6), "the envelope decides");
    assert_eq!(
        t.params().gain(),
        0.25,
        "the fader's own value is untouched"
    );
    t.set_automation(Vec::new());
    let out = play(&mut t, 4, 0);
    assert!(
        near(out[BLOCK + 10], DC * 0.25, 1e-6),
        "switched off, the fader's value is back"
    );

    let mut e = dc_track();
    e.params().set_gain(0.5);
    let before = play(&mut e, 4, 0);
    e.set_automation(vec![binding(Target::TrackGain, &[])]);
    let after = play(&mut e, 4, 0);
    assert_eq!(before, after, "a lane with no points is no envelope at all");
}

#[test]
fn pan_width_and_an_automated_vca() {
    let mut t = dc_track();
    t.set_automation(vec![binding(Target::TrackPan, &[(0, -1.0)])]);
    let (l, r) = (play(&mut t, 4, 0), play(&mut t, 4, 1));
    assert!(
        near(l[BLOCK + 10], DC, 1e-6) && near(r[BLOCK + 10], 0.0, 1e-6),
        "hard left"
    );

    // The VCA resolve reads the master's fader IN FORCE, so its envelope reaches the member.
    let mut member = dc_track();
    let mut vca = Track::new(2, "Group");
    vca.set_vca(true);
    vca.set_box_id(Uuid::from_u128(7));
    member.set_vca_masters(vec![Uuid::from_u128(7)]);
    vca.set_automation(vec![binding(Target::TrackGain, &[(0, 0.5)])]);
    vca.resolve_automation(0, BLOCK, false, true);
    let find = |id: Uuid| (id == vca.box_id()).then_some(&vca);
    let c = resolve_vca_contribution(&member, &find, 0);
    member
        .params()
        .set_vca_contribution(c.gain, c.muted, c.soloed);
    let out = play(&mut member, 2, 0);
    assert!(
        near(out[BLOCK + 10], DC * 0.5, 1e-6),
        "the group's envelope halves its member"
    );
    assert_eq!(
        member.params().gain(),
        1.0,
        "and the member's fader never moved"
    );
}

#[test]
fn an_automated_mute_fades_rather_than_clicking() {
    let mut t = dc_track();
    let b = BLOCK as i64;
    let mut pts: Vec<AutomationPoint> = [(0, 0.0), (b, 0.0), (2 * b, 1.0)]
        .iter()
        .map(|(p, v)| AutomationPoint::new(*p, *v))
        .collect();
    pts.iter_mut().for_each(|p| p.curve = HOLD); // a switch is stored held
    t.set_automation(vec![AutomationBinding {
        target: Target::TrackMute,
        curve: Arc::new(AutomationCurve::new(pts)),
    }]);
    let out = play(&mut t, 4, 0);
    assert!(near(out[10], DC, 1e-6), "open");
    assert!(near(out[3 * BLOCK], 0.0, 1e-6), "muted");
    assert!(
        worst_step(&out) < 2.0 * DC / BLOCK as f32,
        "a fade, not a cliff: {}",
        worst_step(&out)
    );
    assert!(
        t.params().effective_muted(),
        "and the M button reads it as muted"
    );
}

#[test]
fn device_parameters_and_mix_follow_their_envelopes() {
    let mut t = dc_track();
    let mut inst = FakeGain::new();
    let spec = ProcessSpec {
        sample_rate: SR,
        min_frames: 1,
        max_frames: BLOCK as u32,
    };
    let info = FxDeviceInfo::of(&inst);
    t.add_effect(
        FxDevice {
            processor: inst.activate(&spec).unwrap(),
            info,
        },
        Uuid::nil(),
    );
    t.set_automation(vec![binding(
        Target::DeviceParam {
            tree: 0,
            device: 0,
            param: GAIN,
            scale: ParamScale::Plain,
        },
        &[(0, 0.25)],
    )]);
    let out = play(&mut t, 2, 0);
    assert!(
        near(out[10], DC * 0.25, 1e-6),
        "the parameter is set at the block's first sample: {}",
        out[10]
    );

    t.set_automation(vec![
        binding(
            Target::DeviceParam {
                tree: 0,
                device: 0,
                param: GAIN,
                scale: ParamScale::Plain,
            },
            &[(0, 0.0)],
        ),
        binding(Target::DeviceMix { tree: 0, device: 0 }, &[(0, 0.5)]),
    ]);
    let out = play(&mut t, 2, 0);
    assert!(
        near(out[BLOCK + 10], DC * 0.5, 1e-6),
        "half wet of silence plus half dry: {}",
        out[BLOCK + 10]
    );
    assert_eq!(t.fx_tree_graph(0).unwrap().mix(0), 0.5);
}

#[test]
fn send_envelopes_are_left_for_the_render() {
    let mut t = dc_track();
    t.set_automation(vec![
        binding(Target::SendGain { send: 1 }, &[(0, 0.25)]),
        binding(Target::SendMute { send: 1 }, &[(0, 1.0)]),
        binding(Target::SendPan { send: 0 }, &[(0, -3.0)]),
    ]);
    t.resolve_automation(0, BLOCK, false, true);
    let s = t.automated_sends();
    assert_eq!(s.len(), 3, "sized for every send target");
    assert_eq!(
        (s[0].index, s[0].gain, s[0].mute),
        (Some(1), Some(0.25), None)
    );
    assert_eq!((s[1].index, s[1].mute), (Some(1), Some(true)));
    assert_eq!(
        (s[2].index, s[2].pan),
        (Some(0), Some(-1.0)),
        "a pan is clamped"
    );
}

fn cc(controller: u8, value: u8, time: u32) -> Event {
    Event {
        time,
        kind: EventKind::Midi {
            port: 0,
            bytes: [0xb0, controller, value],
        },
    }
}

#[test]
fn a_controller_envelope_is_quantised_and_sent_only_when_it_moves() {
    let mut t = Track::new(1, "MIDI");
    t.prepare(SR, BLOCK);
    let span = 4 * BLOCK as i64;
    t.set_automation(vec![binding(
        Target::MidiCc { cc: 74 },
        &[(0, 0.0), (span, 127.0)],
    )]);
    let (mut values, mut sends) = (Vec::new(), 0);
    for b in 0..8 {
        t.resolve_automation((b * BLOCK) as i64, BLOCK, true, false);
        let c = t.automated_ccs();
        assert_eq!((c.len(), c[0].number), (1, 74));
        values.push(c[0].value);
        sends += c[0].changed as i32;
    }
    assert_eq!(values[0], 0);
    assert!(values[3] < 127 && values[4] >= 127, "{values:?}");
    assert_eq!(sends, 5, "only the blocks where it moved: {values:?}");
    t.resolve_automation(span, BLOCK, true, false);
    assert!(!t.automated_ccs()[0].changed, "a held value is not resent");
    t.reset_cc_chase();
    t.resolve_automation(span, BLOCK, true, false);
    assert!(
        t.automated_ccs()[0].changed && t.automated_ccs()[0].value == 127,
        "a transport edge re-sends it"
    );

    // On the MIDI path: the envelope's controller replaces any in the stream, at the top of the block.
    t.reset_cc_chase();
    t.resolve_automation(span, BLOCK, true, false);
    t.params().set_midi_output_channel(3);
    let mut midi = EventList::with_capacity(16);
    midi.push(cc(74, 5, 10));
    midi.push(cc(1, 9, 20));
    t.inject_automated_ccs(&mut midi);
    let got: Vec<(u32, [u8; 3])> = midi
        .as_slice()
        .iter()
        .filter_map(|e| match e.kind {
            EventKind::Midi { bytes, .. } => Some((e.time, bytes)),
            _ => None,
        })
        .collect();
    assert_eq!(
        got,
        [(0, [0xb2, 74, 127]), (20, [0xb0, 1, 9])],
        "owned out, envelope in on channel 3"
    );
}

#[test]
fn a_controller_plays_its_lane_live() {
    let mut t = dc_track();
    let input = Arc::new(CcInput::new(7, Uuid::from_u128(1)));
    let mut live = LiveControl::new(Target::TrackGain);
    live.armed = true;
    live.envelope_in_force = true;
    live.value_range = ValueRange::linear(0.0, 1.0);
    t.set_cc_captures(vec![CcCapture {
        input: Arc::clone(&input),
        live,
    }]);
    t.set_automation(vec![binding(Target::TrackGain, &[(0, 1.0)])]);
    assert!(t.capture_incoming_cc(7, 0) && !t.capture_incoming_cc(8, 0));
    assert_eq!(input.value(), 0);

    // Stopped: the controller has the target and keeps it once quiet.
    t.resolve_automation(0, BLOCK, false, false);
    assert_eq!(
        t.params().auto_gain.end_value(),
        0.0,
        "the knob at zero beats the envelope"
    );
    for _ in 0..100 {
        t.resolve_automation(0, BLOCK, false, false);
    }
    assert_eq!(
        t.params().auto_gain.end_value(),
        0.0,
        "quiet and stopped, it keeps what it left"
    );

    // Rolling in Touch, quiet: the envelope has it back.
    for _ in 0..100 {
        t.resolve_automation(0, BLOCK, false, true);
    }
    assert_eq!(t.params().auto_gain.end_value(), 1.0, "touch hands it back");
    // A move while rolling in Latch keeps it to the stop.
    let mut latch = LiveControl::new(Target::TrackGain);
    (latch.armed, latch.hold, latch.envelope_in_force) = (true, Hold::Latch, true);
    t.set_cc_captures(vec![CcCapture {
        input: Arc::clone(&input),
        live: latch,
    }]);
    t.capture_incoming_cc(7, 127);
    t.capture_incoming_cc(7, 64);
    for _ in 0..100 {
        t.resolve_automation(0, BLOCK, false, true);
    }
    let v = t.params().auto_gain.end_value();
    assert!(near(v, 64.0 / 127.0, 1e-6), "latched at what it left: {v}");
    t.resolve_automation(0, BLOCK, true, true);
    assert_eq!(
        t.params().auto_gain.end_value(),
        1.0,
        "a bounce is what was written, not the knob"
    );

    let mut midi = EventList::with_capacity(8);
    midi.push(cc(7, 3, 0));
    midi.push(cc(10, 3, 0));
    t.take_captured_ccs(&mut midi);
    assert_eq!(midi.len(), 1, "a captured controller travels no further");
}
