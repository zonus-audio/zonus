//! The FX graph and a track's FX trees: serial and parallel containers, mute, solo, bypass, mix and
//! mute dry, latency compensation inside a chain and across a bank, the sidechain feed, MIDI through
//! the chain, and the tap↔return model (`Tests_FxTrees` "[fx bank]", "[fx tap-return]",
//! "[fx bank PDC]", "[fx: mute dry]", `Tests_SidechainTrees` at the engine level). Devices are
//! small processors written here, plus the plugin API's own `FakeGain` for the path a real plugin
//! takes (instance, activation, a parameter event).

use zonus_box::Uuid;
use zonus_engine::buffer::AudioBuffer;
use zonus_engine::fx_graph::{FxDevice, FxDeviceInfo, FxGraph};
use zonus_engine::pan_law::PanLaw;
use zonus_engine::track::{PathPoint, Track};
use zonus_model::fx_tree::Node;
use zonus_plugin_api::fake::{FakeGain, GAIN};
use zonus_plugin_api::{
    AudioPort, AudioPortLayout, Event, EventKind, EventList, NotePorts, PluginInstance,
    PluginProcessor, PluginState, ProcessIo, ProcessSpec, ProcessStatus, Transport,
};

const SR: f64 = 48000.0;
const BLOCK: usize = 256;

fn port(sidechain: bool) -> AudioPort {
    AudioPort {
        name: if sidechain { "Sidechain" } else { "Main" }.into(),
        channels: 2,
        main: !sidechain,
        sidechain,
    }
}

fn info(latency: u32, sidechain: bool, midi: (u32, u32)) -> FxDeviceInfo {
    let mut inputs = vec![port(false)];
    if sidechain {
        inputs.push(port(true));
    }
    FxDeviceInfo {
        name: "test".into(),
        ports: AudioPortLayout {
            inputs,
            outputs: vec![port(false)],
        },
        note_ports: NotePorts {
            inputs: midi.0,
            outputs: midi.1,
        },
        latency,
        missing: false,
    }
}

/// Output = input x gain, delayed by `delay` (a latency it reports and really has), or with
/// `listen` the sidechain input instead; with `arp` one note-on per block, as a MIDI producer.
struct Test {
    gain: f32,
    ring: Vec<Vec<f32>>,
    w: usize,
    listen: bool,
    arp: bool,
}

impl PluginProcessor for Test {
    fn process(&mut self, io: &mut ProcessIo<'_>) -> ProcessStatus {
        let n = io.frames;
        let src = if self.listen { 1 } else { 0 };
        for ch in 0..io.outputs[0].channels.len() {
            for i in 0..n {
                let x = io.inputs[src].channels.get(ch).map_or(0.0, |c| c[i]) * self.gain;
                let y = if self.ring.is_empty() {
                    x
                } else {
                    let len = self.ring[ch].len();
                    let y = self.ring[ch][(self.w + i) % len];
                    self.ring[ch][(self.w + i) % len] = x;
                    y
                };
                io.outputs[0].channels[ch][i] = y;
            }
        }
        if let Some(r) = self.ring.first() {
            self.w = (self.w + n) % r.len();
        }
        if self.arp {
            io.events_out.push(note(60));
        }
        ProcessStatus::Continue
    }
    fn reset(&mut self) {
        self.ring.iter_mut().for_each(|r| r.fill(0.0));
    }
}

fn note(key: u8) -> Event {
    Event {
        time: 0,
        kind: EventKind::NoteOn {
            port: 0,
            channel: 0,
            key,
            velocity: 1.0,
            note_id: -1,
        },
    }
}

fn dev(gain: f32, delay: u32) -> FxDevice {
    FxDevice {
        processor: Box::new(Test {
            gain,
            ring: if delay > 0 {
                vec![vec![0.0; delay as usize]; 2]
            } else {
                Vec::new()
            },
            w: 0,
            listen: false,
            arp: false,
        }),
        info: info(delay, false, (0, 0)),
    }
}

fn graph(devs: Vec<FxDevice>) -> FxGraph {
    let mut g = FxGraph::new();
    for d in devs {
        g.add_effect(d, Uuid::nil());
    }
    g.prepare(SR, BLOCK, 2, 2);
    g
}

fn dc(v: f32, n: usize) -> AudioBuffer {
    AudioBuffer::from_channels(vec![vec![v; n]; 2])
}

fn run(g: &mut FxGraph, input: f32) -> f32 {
    let mut b = dc(input, 64);
    let mut midi = EventList::with_capacity(16);
    g.process(&mut b, 64, &mut midi, None, &Transport::default());
    b.sample(0, 10)
}

#[test]
fn serial_chains_and_parallel_sums() {
    let mut g = graph(vec![dev(0.5, 0), dev(0.5, 0)]);
    assert_eq!(run(&mut g, 1.0), 0.25, "in series the gains multiply");
    g.move_parallel(1, 0);
    assert_eq!(run(&mut g, 1.0), 1.0, "in parallel the branches sum");
    g.set_muted(1, true);
    assert_eq!(run(&mut g, 1.0), 0.5, "a muted branch adds nothing");
    g.set_muted(1, false);
    g.set_soloed(0, true);
    assert_eq!(run(&mut g, 1.0), 0.5, "a solo silences the sibling branch");
    g.set_soloed(0, false);
    g.set_bypassed(0, true);
    assert_eq!(run(&mut g, 1.0), 1.5, "a bypassed device passes its input");
    g.set_chain_bypassed(true);
    run(&mut g, 1.0); // the block that switches crossfades
    assert_eq!(run(&mut g, 1.0), 1.0, "the whole chain bypassed");
    g.set_chain_bypassed(false);
    run(&mut g, 1.0);
    g.set_bypassed(0, false);
    g.set_layout(&Node::default());
    assert_eq!(
        run(&mut g, 1.0),
        0.25,
        "an empty saved layout is completed to the plain series"
    );

    let mut muted = graph(vec![dev(0.5, 0), dev(1.0, 0)]);
    muted.set_muted(0, true);
    assert_eq!(
        run(&mut muted, 1.0),
        0.0,
        "a muted device in series silences what follows"
    );
    let mut lost = graph(vec![dev(0.5, 0)]);
    let mut stand_in = dev(0.0, 0);
    stand_in.info.missing = true;
    lost.add_effect(stand_in, Uuid::nil());
    assert_eq!(
        run(&mut lost, 1.0),
        0.5,
        "a missing device is pruned from what is heard"
    );
    assert_eq!(lost.num_effects(), 2, "and kept in the chain");
}

/// Counts its `process` calls and passes its input at `gain`.
struct Counted {
    gain: f32,
    calls: std::sync::Arc<std::sync::atomic::AtomicUsize>,
}

impl PluginProcessor for Counted {
    fn process(&mut self, io: &mut ProcessIo<'_>) -> ProcessStatus {
        self.calls
            .fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        for ch in 0..io.outputs[0].channels.len() {
            for i in 0..io.frames {
                io.outputs[0].channels[ch][i] = io.inputs[0].channels[ch][i] * self.gain;
            }
        }
        ProcessStatus::Continue
    }
    fn reset(&mut self) {}
}

/// The whole chain's bypass is read each block (the person's report, 2026-10-26: switching it
/// during playback did nothing until the engine was built again): it keeps the chain's latency, so
/// the track's timing does not move; the block that switches crossfades, so nothing clicks; and
/// while it lasts no device runs.
#[test]
fn the_chain_bypass_is_live_keeps_the_latency_and_crossfades() {
    let calls = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let mut g = graph(vec![
        dev(0.5, 32),
        FxDevice {
            processor: Box::new(Counted {
                gain: 1.0,
                calls: std::sync::Arc::clone(&calls),
            }),
            info: info(0, false, (0, 0)),
        },
    ]);
    let latency = g.latency_samples();
    let block = |g: &mut FxGraph, v: f32| {
        let mut b = dc(v, 64);
        let mut midi = EventList::with_capacity(16);
        g.process(&mut b, 64, &mut midi, None, &Transport::default());
        (b.sample(0, 0), b.sample(0, 40), b.sample(0, 63))
    };
    block(&mut g, 1.0);
    block(&mut g, 1.0);
    let ran = calls.load(std::sync::atomic::Ordering::Relaxed);

    g.set_chain_bypassed(true);
    let switch = block(&mut g, 2.0);
    let steady = block(&mut g, 3.0);
    println!("latency {latency}; switching (first, 40, last) {switch:?}; bypassed {steady:?}");
    assert_eq!(latency, 32, "the chain's latency");
    assert_eq!(g.latency_samples(), latency, "a bypass keeps it");
    assert!(
        (switch.0 - 0.5).abs() < 0.02,
        "the switch starts from what was heard (the chain's 0.5): {}",
        switch.0
    );
    assert_eq!(switch.2, 2.0, "and ends on the dry input: {}", switch.2);
    assert_eq!(
        (steady.0, steady.1),
        (2.0, 3.0),
        "bypassed, the input delayed by the chain's latency"
    );
    assert_eq!(
        calls.load(std::sync::atomic::Ordering::Relaxed),
        ran + 1,
        "no device runs while bypassed (only the switching block)"
    );

    g.set_chain_bypassed(false);
    let back = block(&mut g, 4.0);
    let wet = block(&mut g, 4.0);
    println!("back (first, 40, last) {back:?}; then {wet:?}");
    assert!(
        (back.0 - 3.0).abs() < 0.05,
        "from the dry input: {}",
        back.0
    );
    assert_eq!(wet.1, 2.0, "and the chain again: {}", wet.1);
}

#[test]
fn mix_and_mute_dry() {
    // Two unity branches at mix 0.5 carry the dry twice; muted dry makes mix a level for the wet.
    let mut g = graph(vec![dev(1.0, 0), dev(1.0, 0)]);
    g.move_parallel(1, 0);
    g.set_mix(0, 0.5);
    g.set_mix(1, 0.5);
    assert_eq!(run(&mut g, 1.0), 2.0, "the dry arrives twice");
    g.set_dry_muted(0, true);
    g.set_dry_muted(1, true);
    assert_eq!(run(&mut g, 1.0), 1.0, "wet only");
    g.set_dry_muted(1, false);
    assert_eq!(run(&mut g, 1.0), 1.5, "each block decides for itself");
    let mut q = graph(vec![dev(0.25, 0), dev(0.25, 0)]);
    q.move_parallel(1, 0);
    for i in 0..2 {
        q.set_mix(i, 0.5);
        q.set_dry_muted(i, true);
    }
    assert_eq!(run(&mut q, 1.0), 0.25, "no dry leaks: 2 x 0.5 x 0.25");
    let mut w = graph(vec![dev(0.0, 0)]);
    w.set_mix(0, 0.9995);
    assert_eq!(
        run(&mut w, 1.0),
        0.0,
        "at 0.999 and above a device is fully wet"
    );
}

/// An impulse at sample 0 through `g`, the first `len` samples of channel 0.
fn impulse(g: &mut FxGraph, len: usize) -> Vec<f32> {
    let mut out = Vec::new();
    let mut midi = EventList::with_capacity(16);
    for b in 0..len.div_ceil(64) {
        let mut buf = AudioBuffer::new(2, 64);
        if b == 0 {
            buf.set_sample(0, 0, 1.0);
            buf.set_sample(1, 0, 1.0);
        }
        g.process(&mut buf, 64, &mut midi, None, &Transport::default());
        out.extend_from_slice(buf.channel(0));
    }
    out.truncate(len);
    out
}

#[test]
fn parallel_branches_are_aligned_to_the_slowest() {
    // A latent branch beside a dry one: misaligned, the impulse would come out twice.
    let mut g = graph(vec![dev(1.0, 40), dev(1.0, 0)]);
    g.move_parallel(1, 0);
    assert_eq!(g.latency_samples(), 40);
    let out = impulse(&mut g, 128);
    let hits: Vec<(usize, f32)> = out
        .iter()
        .copied()
        .enumerate()
        .filter(|(_, v)| *v != 0.0)
        .collect();
    assert_eq!(hits, [(40, 2.0)], "one hit, both branches at 40");

    // In series the latencies add; a bypassed latent device still counts.
    let mut s = graph(vec![dev(1.0, 10), dev(1.0, 20)]);
    assert_eq!(s.latency_samples(), 30);
    s.set_bypassed(1, true);
    assert_eq!(s.latency_samples(), 30);
    let out = impulse(&mut s, 64);
    assert_eq!(
        out.iter().position(|v| *v != 0.0),
        Some(10),
        "bypassed, it passes without its delay"
    );
}

#[test]
fn a_sidechain_device_hears_its_feed_slot() {
    let mut g = FxGraph::new();
    g.add_effect(dev(1.0, 0), Uuid::nil());
    g.add_effect(
        FxDevice {
            processor: Box::new(Test {
                gain: 1.0,
                ring: Vec::new(),
                w: 0,
                listen: true,
                arp: false,
            }),
            info: info(0, true, (0, 0)),
        },
        Uuid::nil(),
    );
    g.prepare(SR, BLOCK, 2, 2);
    assert_eq!(
        (g.num_sidechain_slots(), g.sidechain_slot_for_effect(1)),
        (1, 0)
    );
    assert_eq!(g.sidechain_slot_for_effect(0), -1);
    let mut feed = AudioBuffer::new(4, 64);
    feed.channel_mut(2).fill(0.75); // its slot starts at channel 2 of the buffer handed in
    let mut b = dc(1.0, 64);
    let mut midi = EventList::with_capacity(4);
    g.process(
        &mut b,
        64,
        &mut midi,
        Some((&feed, 2)),
        &Transport::default(),
    );
    assert_eq!(b.sample(0, 5), 0.75, "the listener outputs its sidechain");
    let mut b = dc(1.0, 64);
    g.process(&mut b, 64, &mut midi, None, &Transport::default());
    assert_eq!(b.sample(0, 5), 0.0, "no feed is silence");
}

#[test]
fn midi_runs_through_the_chain() {
    let arp = FxDevice {
        processor: Box::new(Test {
            gain: 1.0,
            ring: Vec::new(),
            w: 0,
            listen: false,
            arp: true,
        }),
        info: info(0, false, (1, 1)),
    };
    let mut g = graph(vec![arp]);
    let mut midi = EventList::with_capacity(8);
    midi.push(note(40));
    let mut b = dc(0.0, 64);
    g.process(&mut b, 64, &mut midi, None, &Transport::default());
    let keys: Vec<u8> = midi
        .as_slice()
        .iter()
        .filter_map(|e| match e.kind {
            EventKind::NoteOn { key, .. } => Some(key),
            _ => None,
        })
        .collect();
    assert_eq!(keys, [60], "the chain's MIDI out is what the producer made");

    let mut plain = graph(vec![dev(1.0, 0)]);
    let mut midi = EventList::with_capacity(8);
    midi.push(note(40));
    plain.process(&mut b, 64, &mut midi, None, &Transport::default());
    assert_eq!(
        midi.len(),
        1,
        "a chain that makes no MIDI passes it through"
    );
}

#[test]
fn a_plugin_instance_through_the_api() {
    let mut inst = FakeGain::new();
    inst.load_state(&PluginState::new().with(PluginState::DATA, b"gain=0.5"))
        .unwrap();
    let spec = ProcessSpec {
        sample_rate: SR,
        min_frames: 1,
        max_frames: BLOCK as u32,
    };
    let info = FxDeviceInfo::of(&inst);
    assert!(info.accepts_midi() && info.produces_midi() && info.sidechain_inputs() == 0);
    let processor = inst.activate(&spec).unwrap();
    let mut g = graph(vec![FxDevice { processor, info }]);
    assert_eq!(run(&mut g, 1.0), 0.5, "the gain it was activated with");
    assert!(g.queue_param(0, GAIN, 0.25));
    assert_eq!(
        run(&mut g, 1.0),
        0.25,
        "a parameter event reaches it in the block"
    );
    let back = g.remove_effect(0).unwrap();
    inst.deactivate(back);
    assert_eq!(run(&mut g, 1.0), 1.0, "an empty chain passes");
}

fn fill(b: &mut AudioBuffer, v: f32) {
    for ch in 0..b.num_channels() {
        b.channel_mut(ch).fill(v);
    }
}

#[test]
fn fx_bank() {
    let mut tr = Track::new(40, "bank");
    tr.prepare(SR, 512);
    assert_eq!(tr.num_fx_trees(), 1);
    tr.add_effect(dev(1.0, 0), Uuid::nil());
    let second = tr.add_fx_tree(Uuid::nil(), PathPoint::PrePan, PathPoint::PrePan, 1.0);
    assert_eq!(second, 1);
    tr.fx_tree_graph_mut(1)
        .unwrap()
        .add_effect(dev(0.5, 0), Uuid::nil());
    tr.refresh_sidechain_slots();
    tr.refresh_fx_tree_alignment();
    let mut buf = AudioBuffer::new(2, 128);
    let mut midi = EventList::with_capacity(8);
    fill(&mut buf, 1.0);
    tr.process_pre_fader(&mut buf, 128, &mut midi, 0, false, true);
    assert_eq!(buf.sample(0, 0), 1.5, "two trees sharing a tap SUM");
    tr.set_fx_tree_wet(1, 0.25);
    fill(&mut buf, 1.0);
    tr.process_pre_fader(&mut buf, 128, &mut midi, 0, false, true);
    assert_eq!(
        buf.sample(0, 0),
        1.125,
        "a tree's wet scales its contribution"
    );
    tr.set_fx_tree_enabled(1, false);
    fill(&mut buf, 1.0);
    tr.process_pre_fader(&mut buf, 128, &mut midi, 0, false, true);
    assert_eq!(buf.sample(0, 0), 1.0, "a disabled tree contributes nothing");
    tr.set_fx_tree_enabled(0, false);
    assert!(
        tr.is_fx_tree_enabled(0),
        "the default tree cannot be switched off"
    );
    assert!(
        tr.add_fx_tree(Uuid::nil(), PathPoint::PostFader, PathPoint::PrePan, 1.0) < 0,
        "feedback is refused"
    );
}

#[test]
fn fx_tap_return() {
    let mut midi = EventList::with_capacity(8);
    let mut tr = Track::new(50, "skip");
    tr.prepare(SR, 512);
    tr.params().set_gain(0.25);
    tr.set_fx_tree_anchors(0, PathPoint::PrePan, PathPoint::PostFader);
    let mut buf = AudioBuffer::new(2, 64);
    fill(&mut buf, 1.0);
    tr.process_pre_fader(&mut buf, 64, &mut midi, 0, false, true);
    assert_eq!(
        buf.sample(0, 0),
        0.0,
        "the path is silent after a tap that returns lower"
    );
    tr.apply_fader(&mut buf, 64, PanLaw::Balance0dB);
    assert_eq!(buf.sample(0, 0), 1.0, "the tree returns past the fader");

    let mut add = Track::new(52, "return-only");
    add.prepare(SR, 512);
    assert_eq!(
        add.add_fx_tree(Uuid::nil(), PathPoint::PrePan, PathPoint::PostFader, 1.0),
        1
    );
    fill(&mut buf, 1.0);
    add.process_pre_fader(&mut buf, 64, &mut midi, 0, false, true);
    add.apply_fader(&mut buf, 64, PanLaw::Balance0dB);
    assert_eq!(
        buf.sample(0, 0),
        2.0,
        "a post-fader return sums onto the path"
    );
}

#[test]
fn fx_bank_pdc() {
    let mut tr = Track::new(60, "pdc");
    tr.add_effect(dev(1.0, 64), Uuid::nil());
    assert_eq!(
        tr.add_fx_tree(Uuid::nil(), PathPoint::PrePan, PathPoint::PrePan, 1.0),
        1
    );
    tr.prepare(SR, 512);
    assert_eq!(
        (tr.fx_tree_align_samples(0), tr.fx_tree_align_samples(1)),
        (0, 64)
    );
    let mut buf = AudioBuffer::new(2, 256);
    buf.set_sample(0, 0, 1.0);
    buf.set_sample(1, 0, 1.0);
    let mut midi = EventList::with_capacity(8);
    tr.process_pre_fader(&mut buf, 256, &mut midi, 0, false, true);
    assert_eq!(
        (buf.sample(0, 0), buf.sample(0, 64)),
        (0.0, 2.0),
        "both trees land on one sample"
    );

    let mut solo = Track::new(61, "solo");
    solo.add_effect(dev(1.0, 64), Uuid::nil());
    solo.prepare(SR, 512);
    assert_eq!(
        solo.fx_tree_align_samples(0),
        0,
        "a lone tree is never held back"
    );
}

mod inserts {
    use zonus_box::Uuid;
    use zonus_engine::fx_inserts::{Slot, flatten_layout, is_plain_series};
    use zonus_model::fx_tree::{Kind, Node};

    fn node(kind: Kind, children: Vec<Node>) -> Node {
        Node {
            kind,
            device: -1,
            children,
        }
    }
    fn names(slots: &[Slot], ids: &[Uuid], names: &[&str]) -> String {
        slots
            .iter()
            .filter_map(|s| {
                ids.iter()
                    .position(|i| *i == s.device_box_id)
                    .map(|i| names[i])
            })
            .collect::<Vec<_>>()
            .join(" ")
    }

    #[test]
    fn a_tree_becomes_a_strip() {
        let n = ["A", "B1", "B2", "R1", "R2", "Z"];
        let ids: Vec<Uuid> = (1..=6).map(Uuid::from_u128).collect();
        let s = flatten_layout(
            &node(
                Kind::Serial,
                vec![Node::device(0), Node::device(1), Node::device(2)],
            ),
            &ids,
            0,
        );
        assert_eq!(names(&s, &ids, &n), "A B1 B2");
        assert!(is_plain_series(&s));

        let tree = node(
            Kind::Serial,
            vec![
                Node::device(0),
                node(
                    Kind::Parallel,
                    vec![
                        node(Kind::Serial, vec![Node::device(1), Node::device(2)]),
                        node(Kind::Serial, vec![Node::device(3), Node::device(4)]),
                    ],
                ),
                Node::device(5),
            ],
        );
        let s = flatten_layout(&tree, &ids, 0);
        assert_eq!(
            names(&s, &ids, &n),
            "A B1 B2 R1 R2 Z",
            "the left branch first"
        );
        assert!(!is_plain_series(&s));
        let at = |name: &str| s[n.iter().position(|x| *x == name).unwrap()];
        assert_eq!((at("B2").depth, at("B2").branch), (1, 0));
        assert_eq!((at("R1").depth, at("R1").branch), (1, 1));
        assert_eq!(at("Z").depth, 0);

        let nested = node(
            Kind::Parallel,
            vec![
                Node::device(0),
                node(Kind::Parallel, vec![Node::device(1), Node::device(2)]),
                Node::device(5),
            ],
        );
        let s = flatten_layout(&nested, &ids, 0);
        assert_eq!(names(&s, &ids, &n), "A B1 B2 Z");
        assert_eq!(s.iter().map(|x| x.depth).max(), Some(2));
        let serial_in_serial = node(
            Kind::Serial,
            vec![node(Kind::Serial, vec![Node::device(0)]), Node::device(1)],
        );
        assert!(is_plain_series(&flatten_layout(&serial_in_serial, &ids, 0)));
        assert_eq!(
            flatten_layout(
                &node(Kind::Serial, vec![Node::device(0), Node::device(7)]),
                &ids[..1],
                0
            )
            .len(),
            1
        );
        assert!(flatten_layout(&Node::default(), &ids, 0).is_empty());
    }
}
