//! The track commands (C++ `MainComponent::perform`'s track verbs): adding tracks, and the verbs on
//! the selected track.

use zonus_app_core::clip_commands::KeyFocus;
use zonus_app_core::command_state;
use zonus_app_core::commands;
use zonus_app_core::menu_rows::MenuRow;
use zonus_app_core::track_commands::{TrackOutcome, perform};
use zonus_app_core::track_layout::TrackRows;
use zonus_app_core::view_state::ViewState;
use zonus_box::Uuid;
use zonus_model::plugin::PluginRef;
use zonus_model::project::Project;
use zonus_model::schema::key;

fn flag(p: &Project, t: Uuid, k: &str) -> bool {
    p.track_box(t).is_some_and(|b| b.get(k).to_bool())
}

#[test]
fn add_track_appends_and_selects_one_and_the_verbs_act_on_the_selection() {
    let mut p = Project::new();
    p.ensure_master_track();
    let mut v = ViewState::default();
    let rows = TrackRows::of(&p);
    let n = p.tracks().len();
    assert_eq!(
        perform(commands::ADD_TRACK, &mut p, &mut v, &rows),
        Some(TrackOutcome::Structure)
    );
    assert_eq!(p.tracks().len(), n + 1);
    let t = v.selected_track().expect("the new track is selected");
    assert_eq!(p.track_box(t).unwrap().get(key::NAME).to_text(), "Track 1");
    p.graph_mut().clear_history();

    let rows = TrackRows::of(&p);
    for (id, k) in [
        (commands::MUTE_SELECTED_TRACK, key::MUTED),
        (commands::SOLO_SELECTED_TRACK, key::SOLOED),
        (commands::SOLO_SAFE_TRACK, key::SOLO_SAFE),
        (commands::ARM_SELECTED_TRACK, key::ARMED),
        (commands::MONITOR_SELECTED_TRACK, key::MONITORING),
    ] {
        assert_eq!(
            perform(id, &mut p, &mut v, &rows),
            Some(TrackOutcome::Params)
        );
        assert!(flag(&p, t, k), "{k} on");
    }
    assert_eq!(
        perform(commands::RENAME_TRACK, &mut p, &mut v, &rows),
        Some(TrackOutcome::Rename(t))
    );
    assert_eq!(
        perform(commands::DUPLICATE_TRACK, &mut p, &mut v, &rows),
        Some(TrackOutcome::Structure)
    );
    assert_eq!(p.tracks().len(), n + 2);
    let rows = TrackRows::of(&p);
    assert_eq!(
        perform(commands::DELETE_TRACK, &mut p, &mut v, &rows),
        Some(TrackOutcome::Structure)
    );
    assert_eq!(p.tracks().len(), n + 1, "the selected one went");
    assert_eq!(
        perform(commands::UNDO, &mut p, &mut v, &rows),
        None,
        "not a track command"
    );
}

#[test]
fn nothing_selected_is_nothing_done() {
    let mut p = Project::new();
    p.add_track("A", Uuid::nil());
    p.graph_mut().clear_history();
    let mut v = ViewState::default();
    let rows = TrackRows::of(&p);
    assert_eq!(
        perform(commands::MUTE_SELECTED_TRACK, &mut p, &mut v, &rows),
        Some(TrackOutcome::Nothing)
    );
    assert!(!p.graph().can_undo());
}

#[test]
fn coalesce_vca_bakes_the_selected_groups_fader_or_says_why_not() {
    let mut p = Project::new();
    let a = p.add_track("A", Uuid::nil());
    let vca = p.add_vca_track("");
    p.assign_to_vca(a, vca);
    let mut v = ViewState::default();
    let rows = TrackRows::of(&p);
    let refused = |o: Option<TrackOutcome>| matches!(o, Some(TrackOutcome::Refused(_)));
    assert!(
        refused(perform(commands::COALESCE_VCA, &mut p, &mut v, &rows)),
        "nothing selected: refused, with the reason"
    );
    v.select_track(Some(vca));
    p.set_track_gain(vca, 0.5);
    assert_eq!(
        perform(commands::COALESCE_VCA, &mut p, &mut v, &rows),
        Some(TrackOutcome::Params)
    );
    assert_eq!((p.track_gain(a), p.track_gain(vca)), (0.5, 1.0), "baked in");
    p.undo();
    assert_eq!(
        (p.track_gain(a), p.track_gain(vca)),
        (1.0, 0.5),
        "one undo step"
    );
    // Past the fader's +6 dB top: refused, nothing changed.
    p.set_track_gain(a, 1.9);
    p.set_track_gain(vca, 1.9);
    assert!(refused(perform(
        commands::COALESCE_VCA,
        &mut p,
        &mut v,
        &rows
    )));
    assert_eq!(p.track_gain(vca), 1.9);
}

/// "test.multiout" is a kit with three outputs; anything else an instrument with one.
#[derive(Debug)]
struct Kit;

impl zonus_model::project::DeviceRuntime for Kit {
    fn running_state(&self, _: &zonus_box::BoxData) -> Option<zonus_model::project::RunningState> {
        None
    }
    fn whole_state(&self, _: &zonus_box::BoxData) -> Option<zonus_model::project::RunningState> {
        None
    }
    fn running(&self, _: &zonus_box::BoxData) -> Option<bool> {
        Some(false)
    }
    fn processor(&self, d: &zonus_box::BoxData) -> Option<zonus_model::project::ProcessorFacts> {
        use zonus_model::project::OutputBus;
        let bus = |name: &str, count| OutputBus {
            name: name.into(),
            count,
        };
        let id = PluginRef::of(d).unwrap_or_default().id;
        Some(zonus_model::project::ProcessorFacts {
            name: d.get(zonus_model::schema::key::NAME).to_text(),
            accepts_midi: true,
            outputs: if id == "test.multiout" {
                vec![bus("Main", 2), bus("Snare", 2), bus("Hat", 1)]
            } else {
                vec![bus("Out", 2)]
            },
            ..Default::default()
        })
    }
}

/// C++ `createInstrumentOutputTracks`: offered on a track whose instrument has several outputs,
/// enabled until they have tracks, and carried out from the Track menu and the header's menu alike.
#[test]
fn create_tracks_for_instrument_outputs_is_offered_where_it_can_run() {
    use zonus_app_core::header_menu as hm;
    use zonus_app_core::track_layout::TrackRows;
    let mut p = Project::new();
    p.set_device_runtime(Some(Box::new(Kit)));
    let drums = p.add_track("Drums", Uuid::nil());
    let keys = p.add_track("Keys", Uuid::nil());
    p.add_plugin_effect(drums, &PluginRef::new("clap", "test.multiout", "Kit"));
    p.add_plugin_effect(keys, &PluginRef::new("clap", "test.mono", "Piano"));
    let mut v = ViewState::default();
    let item = |p: &Project, v: &ViewState, t: Uuid| {
        let menu = hm::track_menu(p, v, &TrackRows::of(p), t, &[]);
        menu.into_iter().find_map(|r| match r {
            MenuRow::Item {
                id, label, enabled, ..
            } if id == commands::CREATE_INSTRUMENT_OUTPUT_TRACKS.0 => Some((label, enabled)),
            _ => None,
        })
    };
    assert_eq!(item(&p, &v, keys), None, "not on a one-output instrument");
    assert_eq!(
        item(&p, &v, drums),
        Some(("Create Tracks for Instrument Outputs".into(), true))
    );
    v.select_track(Some(drums));
    let facts = command_state::gather(&p, &v, false, KeyFocus::Lanes);
    assert!(command_state::enabled(
        commands::CREATE_INSTRUMENT_OUTPUT_TRACKS,
        &facts
    ));
    let rows = TrackRows::of(&p);
    let done = perform(
        commands::CREATE_INSTRUMENT_OUTPUT_TRACKS,
        &mut p,
        &mut v,
        &rows,
    );
    assert!(matches!(done, Some(TrackOutcome::Structure)), "{done:?}");
    assert_eq!(
        p.tracks().len(),
        5,
        "a folder and two output tracks: {}",
        p.tracks().len()
    );
    let (label, enabled) = item(&p, &v, drums).expect("still offered");
    assert!(
        !enabled && label.contains("already uses all its outputs"),
        "greyed, saying why: {label}"
    );
    let facts = command_state::gather(&p, &v, false, KeyFocus::Lanes);
    assert!(!command_state::enabled(
        commands::CREATE_INSTRUMENT_OUTPUT_TRACKS,
        &facts
    ));
}
