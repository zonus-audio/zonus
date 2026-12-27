//! The GUI's single reader of the meters, the gesture that commits once, and the busses a project
//! carries (the C++ `MeteringState`, `ParamGesture` and `AudioRouting`, and the "a save is not an
//! edit" case of `Tests_GraphRuntime`).

use zonus_app_core::audio_routing::*;
use zonus_app_core::audio_settings::{AudioBus, AudioSettings};
use zonus_app_core::metering_state::*;
use zonus_app_core::param_gesture::{GestureStep, ParamGesture};
use zonus_app_core::strip_math::{BAR_DECAY, HOLD_DECAY};
use zonus_box::Uuid;
use zonus_engine::level_meter::LevelMeter;
use zonus_engine::track_params::TrackParams;
use zonus_model::bus_layout::LogicalBus;
use zonus_model::project::Project;

fn block(meter: &LevelMeter, channels: usize, level: f32) {
    let data = vec![vec![level; 64]; channels];
    meter.measure(&data, 64);
}

#[test]
fn the_meters_are_read_once_and_smoothed() {
    let (input, output) = (LevelMeter::default(), LevelMeter::default());
    let track = TrackParams::default();
    let id = Uuid::new_v4();
    let mut m = MeteringState::default();
    let src = |gr| {
        [TrackMeterSource {
            id,
            params: &track,
            gain_reduction_db: gr,
        }]
    };

    block(&track.meter, 2, 0.5);
    block(&track.pre_meter, 2, 0.9);
    block(&output, 4, 1.2);
    m.update(&input, &output, &src(None), None);
    let lv = m.track(id);
    assert_eq!(
        (lv.ch[0].bar, lv.ch[0].peak, lv.ch[0].clip),
        (0.5, 0.5, false),
        "the post-fader tap"
    );
    assert_eq!(m.output().num_channels, 4, "as wide as the source");
    assert!(
        m.output().ch[3].clip,
        "a peak at full scale latches the clip"
    );
    assert_eq!(
        track.pre_meter.read_peak(0),
        0.0,
        "the unused tap was drained"
    );

    // Nothing new: the bar decays, the hold falls slower, the read-out stays.
    m.update(&input, &output, &src(None), None);
    let lv = m.track(id);
    assert!((lv.ch[0].bar - 0.5 * BAR_DECAY).abs() < 1e-6);
    assert!((lv.ch[0].hold - 0.5 * HOLD_DECAY).abs() < 1e-6);
    assert_eq!((lv.max_peak(), m.output().max_peak()), (0.5, 1.2));
    assert_eq!(
        m.output().num_channels,
        4,
        "the width of the last block the source carried"
    );

    m.reset_output_peak();
    assert!(!m.output().ch[3].clip && m.output().max_peak() == 0.0);
    m.reset_track_peak(id);
    assert_eq!(m.track(id).max_peak(), 0.0);
    assert!(m.track(id).ch[0].bar > 0.0, "the live bar keeps flowing");

    // Pre-fader: the other tap.
    m.set_pre_fader(true);
    block(&track.pre_meter, 2, 0.9);
    m.update(&input, &output, &src(None), None);
    assert_eq!(m.track(id).ch[0].peak, 0.9);

    // A track never metered is silence, not a panic.
    assert_eq!(m.track(Uuid::new_v4()).max_peak(), 0.0);
}

#[test]
fn the_midi_light_is_held_and_gain_reduction_is_smoothed() {
    let (input, output) = (LevelMeter::default(), LevelMeter::default());
    let track = TrackParams::default();
    let id = Uuid::new_v4();
    let mut m = MeteringState::default();
    let run = |m: &mut MeteringState, gr: Option<f32>| {
        let src = [TrackMeterSource {
            id,
            params: &track,
            gain_reduction_db: gr,
        }];
        m.update(&input, &output, &src, Some(id));
    };

    track.note_midi_activity();
    run(&mut m, None);
    assert!(m.track(id).midi);
    for tick in 1..MIDI_HOLD_TICKS {
        run(&mut m, None);
        assert!(m.track(id).midi, "still lit {tick} ticks later");
    }
    run(&mut m, None);
    assert!(!m.track(id).midi, "and out after the hold");
    assert!(!m.track(id).has_dynamics);

    run(&mut m, Some(-10.0));
    assert_eq!(
        (m.track(id).gr_db, m.track(id).has_dynamics),
        (-10.0, true),
        "attack is instant"
    );
    run(&mut m, Some(0.0));
    assert!(
        (m.track(id).gr_db - -8.0).abs() < 1e-5,
        "release is slow: {}",
        m.track(id).gr_db
    );
    assert_eq!(
        m.output().gr_db,
        m.track(id).gr_db,
        "the master strip shows the master's dynamics"
    );
}

#[test]
fn a_gesture_is_live_while_held_and_commits_once() {
    let mut g = ParamGesture::new(0.0, 2.0, 1.0);
    assert_eq!(g.grab(), [GestureStep::Touch(true)]);
    assert_eq!(g.changed(1.5), [GestureStep::Live(1.5)]);
    assert_eq!(
        g.changed(9.0),
        [GestureStep::Live(2.0)],
        "clamped to the range"
    );
    assert_eq!(g.sync_if_idle(0.3), None, "a held control is not fought");
    assert_eq!(
        g.release(1.25),
        [GestureStep::Touch(false), GestureStep::Commit(1.25)],
        "touch closes first"
    );
    assert_eq!(g.sync_if_idle(0.3), Some(0.3));
    let reset = g.reset();
    assert_eq!(
        reset,
        [
            GestureStep::Touch(true),
            GestureStep::Live(1.0),
            GestureStep::Touch(false),
            GestureStep::Commit(1.0)
        ]
    );
    assert!(!g.is_held());
}

#[test]
fn a_project_carries_its_bus_set_and_a_save_is_not_an_edit() {
    let mut p = Project::new();
    let t = p.add_track("Keys", Uuid::nil());
    p.set_track_gain(t, 0.5);
    let mut settings = AudioSettings::default();
    settings.output_busses.push(AudioBus::mono("Out 1", 0));
    settings
        .output_busses
        .push(AudioBus::contiguous("Surround", 2, 6));
    settings.master_output_bus = "Out 1".into();
    snapshot_busses_into_project(&settings, &mut p);
    assert_eq!(
        p.output_bus_layout(),
        [
            LogicalBus {
                name: "Out 1".into(),
                width: 1
            },
            LogicalBus {
                name: "Surround".into(),
                width: 6
            }
        ]
    );
    p.undo();
    assert_eq!(
        p.track_gain(t),
        1.0,
        "undo after a save takes back the last edit"
    );

    // Another machine: the project's busses arrive unbound, as wide as they were; the master bus
    // stays the project's.
    let mut here = AudioSettings::default();
    assert!(merge_project_busses_into_settings(&p, &mut here));
    let surround = here.find_output_bus("Surround").unwrap();
    assert_eq!((surround.width(), surround.channel(0)), (6, -1));
    assert!(!merge_project_busses_into_settings(&p, &mut here), "once");
    assert_eq!(
        effective_master_output_bus(&p, &here),
        here.master_output_bus
    );
    p.set_master_output_bus_name("Surround");
    assert_eq!(effective_master_output_bus(&p, &here), "Surround");
    assert_eq!(
        master_output_channels(&p, &here),
        [0, 1],
        "unbound: the first two"
    );
    assert_eq!(master_output_channels(&p, &settings), [2, 3, 4, 5, 6, 7]);

    // The click: no bus is the monitor mix, and so is a bus that is not bound.
    assert_eq!(metronome_output_channels(&settings), (-1, -1));
    settings.metronome_output_bus = "Out 1".into();
    assert_eq!(
        metronome_output_channels(&settings),
        (0, 0),
        "a mono bus twice"
    );
    here.metronome_output_bus = "Surround".into();
    assert_eq!(metronome_output_channels(&here), (-1, -1));
}
