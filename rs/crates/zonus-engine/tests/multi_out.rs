//! Multi-output instruments through the engine, C++ `Tests_MultiOutInstruments` (MC-4):
//! a device declaring several output ports writes each on its own
//! track channels, end to end, as many as fit the track; and "Create Tracks for Instrument Outputs"
//! on a running instrument gives each further output a track that hears it. The model's half of the
//! command is `zonus-model/tests/instruments.rs`.

use zonus_box::Uuid;
use zonus_engine::buffer::AudioBuffer;
use zonus_engine::fx_graph::{FxDevice, FxDeviceInfo, FxGraph};
use zonus_model::plugin::PluginRef;
use zonus_model::project::{OutputBus, output_buses_of};
use zonus_plugin_api::{EventList, NotePorts, PluginInstance, ProcessSpec, Transport};

use crate::devices_fixture;
use devices_fixture::multi_out::{MultiOut, level_of};
use devices_fixture::*;

const N: usize = 64;

/// What a channel nobody wrote to still holds: its own tag.
fn tag_of(ch: usize) -> f32 {
    0.9 - 0.01 * ch as f32
}

fn near(a: f32, b: f32) -> bool {
    (a - b).abs() < 1.0e-5
}

/// One block through the chain on `channels` tagged channels; the level each channel ends at.
fn run(g: &mut FxGraph, channels: usize) -> Vec<f32> {
    let mut b = AudioBuffer::from_channels((0..channels).map(|c| vec![tag_of(c); N]).collect());
    let mut midi = EventList::with_capacity(16);
    g.process(&mut b, N, &mut midi, None, &Transport::default());
    (0..channels).map(|c| b.sample(c, 10)).collect()
}

fn kit_graph(channels: usize) -> FxGraph {
    let mut kit = MultiOut::new();
    let spec = ProcessSpec {
        sample_rate: SR,
        min_frames: 1,
        max_frames: N as u32,
    };
    let device = FxDevice {
        processor: kit.activate(&spec).unwrap(),
        info: FxDeviceInfo {
            name: "Kit".into(),
            ports: MultiOut::ports(),
            note_ports: NotePorts {
                inputs: 1,
                outputs: 0,
            },
            latency: 0,
            missing: false,
        },
    };
    let mut g = FxGraph::new();
    g.add_effect(device, Uuid::nil());
    g.prepare(SR, N, channels, 2);
    g
}

#[test]
fn the_buses_lie_end_to_end_as_many_as_fit() {
    let outputs: Vec<OutputBus> = MultiOut::ports()
        .outputs
        .iter()
        .map(|p| OutputBus {
            name: p.name.clone(),
            count: p.channels as i32,
        })
        .collect();
    let describe = |room| {
        output_buses_of(&outputs, room)
            .iter()
            .map(|b| format!("{}@{}x{}", b.name, b.first, b.count))
            .collect::<Vec<_>>()
            .join(" ")
    };
    assert_eq!(
        [describe(64), describe(4), describe(1)],
        [
            "Main@0x2 Snare@2x2 Hat@4x1",
            "Main@0x2 Snare@2x2",
            "Main@0x2"
        ],
        "as declared, as many as fit -- the main out always"
    );
}

#[test]
fn an_instrument_using_all_its_outputs_writes_each_on_its_own_channels() {
    let (m1, m2) = (level_of(0, 0), level_of(0, 1));
    let (s1, s2, hat) = (level_of(1, 0), level_of(1, 1), level_of(2, 0));
    let mut g = kit_graph(5);

    let main_only = run(&mut g, 5);
    let expected = [m1, m2, tag_of(2), tag_of(3), tag_of(4)];
    assert!(
        main_only.iter().zip(expected).all(|(a, b)| near(*a, b)) && g.device_width(0) == 2,
        "until asked, the main out on 1/2 and 3-5 left alone: {main_only:?}, width {}",
        g.device_width(0)
    );

    g.set_all_outputs(0, true);
    let all = run(&mut g, 5);
    assert!(
        all.iter()
            .zip([m1, m2, s1, s2, hat])
            .all(|(a, b)| near(*a, b))
            && g.device_width(0) == 5,
        "with all its outputs: main on 1/2, Snare on 3/4, Hat on 5: {all:?}, width {}",
        g.device_width(0)
    );

    // The track's width decides which outputs fit.
    g.prepare(SR, N, 4, 2);
    let four = run(&mut g, 4);
    let four_width = g.device_width(0);
    g.prepare(SR, N, 5, 2);
    let five = run(&mut g, 5);
    assert!(
        four.iter().zip([m1, m2, s1, s2]).all(|(a, b)| near(*a, b))
            && four_width == 4
            && five
                .iter()
                .zip([m1, m2, s1, s2, hat])
                .all(|(a, b)| near(*a, b)),
        "narrowed to four the Hat has no room and is left off, the Snare kept; widened again it \
         is back: {four:?} (width {four_width}) / {five:?}"
    );
}

#[test]
fn create_tracks_for_instrument_outputs_hears_each_output_on_its_track() {
    let (mut p, _) = project("multi-out");
    let drums = p.add_track("Drums", Uuid::nil());
    let other = p.add_track("Other", Uuid::nil());
    let dev = p.add_plugin_effect(drums, &PluginRef::new("clap", "test.multiout", "Kit"));
    let mut rig = live_rig(FakeFactory::default());
    rig.handle.rebuild(&mut p).unwrap();
    p.set_device_runtime(Some(Box::new(rig.handle.running_devices())));

    assert_eq!(p.can_create_tracks_for_instrument_outputs(drums), Ok(()));
    assert_eq!(
        p.can_create_tracks_for_instrument_outputs(other),
        Err("The track has no instrument.".into())
    );
    let tracks_before = p.tracks().len();
    let created = p.create_tracks_for_instrument_outputs(drums);
    assert_eq!(created.len(), 3, "a folder and a track per further output");
    let (snare, hat) = (created[1], created[2]);

    rig.handle.rebuild(&mut p).unwrap();
    rig.play(4);
    let peak = |t: Uuid, ch: usize| {
        rig.handle
            .track_params(t)
            .map_or(-1.0, |params| params.pre_meter.read_peak(ch))
    };
    let (snare_l, snare_r, hat_l, hat_r) =
        (peak(snare, 0), peak(snare, 1), peak(hat, 0), peak(hat, 1));
    assert!(
        near(snare_l, level_of(1, 0))
            && near(snare_r, level_of(1, 1))
            && hat_l > 0.0
            && near(hat_l, hat_r),
        "the Snare track hears the Snare output on its 1/2, the Hat track the mono Hat on both \
         sides: {snare_l}/{snare_r}, {hat_l}/{hat_r}"
    );
    let width = |rig: &LiveRig| {
        rig.handle
            .device_widths()
            .into_iter()
            .find(|(id, _)| *id == dev)
            .map_or(-1, |(_, w)| w)
    };
    assert!(
        p.effect_all_outputs(dev) && width(&rig) == 5,
        "the box says all outputs, and the running device covers all five: {}",
        width(&rig)
    );
    assert!(
        p.can_create_tracks_for_instrument_outputs(drums)
            .is_err_and(|why| why.contains("already")),
        "not offered twice"
    );

    p.undo();
    rig.handle.rebuild(&mut p).unwrap();
    assert!(
        p.tracks().len() == tracks_before
            && p.track_channels(drums) == 2
            && !p.effect_all_outputs(dev)
            && p.sends(drums).is_empty()
            && width(&rig) == 2,
        "one undo takes all of it back: {} tracks, {} wide, {} sends, device width {}",
        p.tracks().len(),
        p.track_channels(drums),
        p.sends(drums).len(),
        width(&rig)
    );
}
