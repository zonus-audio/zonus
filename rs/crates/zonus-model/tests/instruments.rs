//! Instrument tracks and multi-output instruments (`Tests_MidiInstrument`'s instrument track and
//! `Tests_MultiOutInstruments`' model half).

use zonus_box::{BoxData, Uuid};
use zonus_model::plugin::PluginRef;
use zonus_model::project::{
    DeviceRuntime, OutputBus, OutputBusAt, ProcessorFacts, Project, RunningState, output_buses_of,
};
use zonus_model::schema::key;

/// "test.multiout" is a kit with three outputs (Main 2, Snare 2, Hat 1); "test.mono" an
/// instrument with one; anything else an effect.
#[derive(Debug)]
struct Fake;

impl DeviceRuntime for Fake {
    fn running_state(&self, _: &BoxData) -> Option<RunningState> {
        None
    }
    fn whole_state(&self, _: &BoxData) -> Option<RunningState> {
        None
    }
    fn running(&self, _: &BoxData) -> Option<bool> {
        Some(false)
    }
    fn processor(&self, d: &BoxData) -> Option<ProcessorFacts> {
        let bus = |name: &str, count| OutputBus {
            name: name.into(),
            count,
        };
        let id = PluginRef::of(d).unwrap_or_default().id;
        Some(ProcessorFacts {
            name: d.get(key::NAME).to_text(),
            accepts_midi: id != "fx",
            produces_midi: false,
            audio_inputs: 0,
            outputs: match id.as_str() {
                "test.multiout" => vec![bus("Main", 2), bus("Snare", 2), bus("Hat", 1)],
                _ => vec![bus("Output", 2)],
            },
            sidechain_inputs: Vec::new(),
        })
    }
}

fn names(p: &Project) -> Vec<String> {
    p.tracks().iter().map(|t| p.track_name(*t)).collect()
}

#[test]
fn the_buses_lie_end_to_end_as_many_as_fit() {
    let outs = [
        OutputBus {
            name: "Main".into(),
            count: 2,
        },
        OutputBus {
            name: "Empty".into(),
            count: 0,
        },
        OutputBus {
            name: "Snare".into(),
            count: 2,
        },
        OutputBus {
            name: "Hat".into(),
            count: 1,
        },
    ];
    let d = |room| -> Vec<(String, i32, i32)> {
        output_buses_of(&outs, room)
            .into_iter()
            .map(|OutputBusAt { name, first, count }| (name, first, count))
            .collect()
    };
    assert_eq!(d(64).len(), 3);
    assert_eq!(d(64)[2], ("Hat".into(), 4, 1));
    assert_eq!(d(4).len(), 2);
    assert_eq!(d(1), [("Main".into(), 0, 2)], "the main out always");
}

#[test]
fn an_instrument_track_is_one_undo_step_armed_monitoring_and_hearing_any_midi() {
    let mut p = Project::new();
    let before = p.num_tracks();
    let t = p.add_instrument_track(&PluginRef::new(
        "clap",
        "VST3-TestInstrument-1",
        "Test Instrument",
    ));
    assert_eq!(p.num_tracks(), before + 1);
    assert_eq!(p.track_name(t), "Test Instrument");
    let b = p.track_box(t).unwrap();
    assert_eq!(b.get(key::MIDI_INPUT).to_text(), "");
    assert!(
        b.has(key::MIDI_INPUT) && b.get(key::ARMED).to_bool() && b.get(key::MONITORING).to_bool()
    );
    let tree = p.graph().get_box(p.fx_tree_ids(t)[0]).unwrap();
    assert_eq!(zonus_model::schema::child_ids(tree, key::FX).len(), 1);
    p.undo();
    assert_eq!(p.num_tracks(), before, "one undo takes all of it");
    p.redo();
    assert_eq!(p.num_tracks(), before + 1);
    assert!(
        p.add_instrument_track(&PluginRef::new("clap", "", "Nothing"))
            .is_nil()
    );
    let unnamed = p.add_instrument_track(&PluginRef::new("clap", "x", ""));
    assert_eq!(p.track_name(unnamed), "Track 1", "unnamed: the default");
}

#[test]
fn create_tracks_for_instrument_outputs() {
    let mut p = Project::new();
    p.set_device_runtime(Some(Box::new(Fake)));
    let drums = p.add_track("Drums", Uuid::nil());
    let other = p.add_track("Other", Uuid::nil());
    let mono = p.add_track("Mono", Uuid::nil());
    p.set_track_colour(drums, 0xff11_2233);
    let dev = p.add_plugin_effect(drums, &PluginRef::new("clap", "test.multiout", "Kit"));
    p.add_plugin_effect(other, &PluginRef::new("clap", "fx", "Verb"));
    p.add_plugin_effect(mono, &PluginRef::new("clap", "test.mono", "Piano"));
    let before = p.num_tracks();

    assert_eq!(p.can_create_tracks_for_instrument_outputs(drums), Ok(()));
    assert_eq!(
        p.can_create_tracks_for_instrument_outputs(other)
            .unwrap_err(),
        "The track has no instrument."
    );
    assert_eq!(
        p.can_create_tracks_for_instrument_outputs(mono)
            .unwrap_err(),
        "\"Piano\" has one output."
    );
    let io = p.instrument_outputs_of(drums);
    assert_eq!(
        (io.device, io.device_name.as_str(), io.buses.len()),
        (dev, "Kit", 3)
    );

    let created = p.create_tracks_for_instrument_outputs(drums);
    assert_eq!(created.len(), 3);
    assert_eq!(
        names(&p),
        ["Kit", "Drums", "Kit Snare", "Kit Hat", "Other", "Mono"]
    );
    let (folder, snare, hat) = (created[0], created[1], created[2]);
    for t in [drums, snare, hat] {
        assert_eq!(p.parent_of(t), folder);
    }
    let tb = p.track_box(drums).unwrap();
    assert_eq!(tb.get(key::CHANNELS).to_int(), 5);
    assert_eq!(tb.get(key::PARENT_COUNT).to_int(), 2);
    assert_eq!(
        p.track_box(folder).unwrap().get(key::COLOUR).to_int(),
        0xff11_2233_u32 as i32
    );
    let sends = p.sends(drums);
    assert_eq!(sends.len(), 2);
    assert_eq!(
        (
            sends[0].target,
            sends[0].tap,
            sends[0].src_first,
            sends[0].src_count
        ),
        (snare, 1, 2, 2)
    );
    assert_eq!(
        (sends[1].target, sends[1].src_first, sends[1].src_count),
        (hat, 4, 1)
    );
    assert!(p.instrument_outputs_of(drums).in_use);
    assert_eq!(
        p.can_create_tracks_for_instrument_outputs(drums)
            .unwrap_err(),
        "\"Kit\" already uses all its outputs."
    );
    assert!(p.create_tracks_for_instrument_outputs(drums).is_empty());
    assert_eq!(
        p.can_create_tracks_for_instrument_outputs(folder)
            .unwrap_err(),
        "The track is a folder."
    );

    p.undo();
    assert_eq!(p.num_tracks(), before, "one undo takes all of it");
    let tb = p.track_box(drums).unwrap();
    assert!(p.parent_of(drums).is_nil() && p.sends(drums).is_empty());
    assert!(!tb.get(key::CHANNELS).to_bool() || tb.get(key::CHANNELS).to_int() == 2);
    assert!(!p.instrument_outputs_of(drums).in_use);
}

#[test]
fn a_bus_named_like_another_is_told_apart_by_its_channels() {
    #[derive(Debug)]
    struct Twins;
    impl DeviceRuntime for Twins {
        fn running_state(&self, _: &BoxData) -> Option<RunningState> {
            None
        }
        fn whole_state(&self, _: &BoxData) -> Option<RunningState> {
            None
        }
        fn running(&self, _: &BoxData) -> Option<bool> {
            Some(false)
        }
        fn processor(&self, _: &BoxData) -> Option<ProcessorFacts> {
            let out = |count| OutputBus {
                name: "Output".into(),
                count,
            };
            Some(ProcessorFacts {
                name: "Synth".into(),
                accepts_midi: true,
                outputs: vec![out(2), out(2), out(1)],
                ..ProcessorFacts::default()
            })
        }
    }
    let mut p = Project::new();
    p.set_device_runtime(Some(Box::new(Twins)));
    p.add_track("Synth", Uuid::nil());
    let t = p.add_track("T", Uuid::nil());
    p.add_plugin_effect(t, &PluginRef::new("clap", "s", "S"));
    p.create_tracks_for_instrument_outputs(t);
    assert_eq!(
        names(&p),
        [
            "Synth",
            "Synth 2",
            "T",
            "Synth Output 3/4",
            "Synth Output 5"
        ]
    );
}
