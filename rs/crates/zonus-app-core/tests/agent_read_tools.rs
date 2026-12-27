use std::path::PathBuf;
use zonus_model::plugin::PluginRef;

use serde_json::{Value, json};
use zonus_app_core::agent::{
    AgentError, CommandContext, ReadContext, ReadRequest, ReadResponse, read,
    tracks_without_instrument,
};
use zonus_app_core::clip_commands::KeyFocus;
use zonus_app_core::command_state;
use zonus_app_core::commands::{self, NameContext};
use zonus_app_core::keys::KeyPress;
use zonus_app_core::metering_state::MeteringState;
use zonus_app_core::session::Session;
use zonus_app_core::shell_model::ShellModel;
use zonus_app_core::view_state::ViewState;
use zonus_box::Uuid;
use zonus_engine::level_meter::LevelMeter;
use zonus_engine::runtime::{BuildOptions, build_tracks_with_devices};
use zonus_engine::runtime_clips::MediaCache;
use zonus_model::midi_clip::MidiClip;
use zonus_model::project::{PathPoint, Project, SendChannels};
use zonus_model::schema::key;
use zonus_plugin_api::devices::{DeviceFactory, DeviceRequest};
use zonus_plugin_api::fake::FakeGain;
use zonus_plugin_api::{PluginError, PluginInstance, PluginResult};

fn reply(project: &Project, request: Value, context: ReadContext<'_>) -> Value {
    let request = serde_json::from_value(request).unwrap();
    let result = read(project, request, context).unwrap();
    let wire = serde_json::to_value(&result).unwrap();
    assert_eq!(
        serde_json::from_value::<ReadResponse>(wire.clone()).unwrap(),
        result
    );
    wire
}

fn read_project(project: &Project, request: Value) -> Value {
    reply(project, request, ReadContext::default())
}

#[test]
fn oracle_project_read_tools_match_the_corpus() {
    let base = std::env::var_os("ZONUS_ORACLE_CORPUS")
        .map(PathBuf::from)
        .or_else(|| {
            std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
                .ancestors()
                .map(|d| d.join("zonus-oracle-corpus-4/2026-10-19"))
                .find(|d| d.is_dir())
        });
    let Some(base) = base.filter(|p| p.is_dir()) else {
        println!("SKIPPED: no oracle corpus");
        return;
    };
    for (name, track, tracks, clips) in [
        ("audio-plain", "Tone A", 4, 2),
        ("audio-plain-44k", "Tone", 2, 1),
        ("automation", "Automated", 2, 1),
        ("comps", "Vocal", 2, 1),
        ("fx-chains", "Chain", 2, 1),
        ("midi-instrument", "Synth", 2, 1),
        ("multichannel", "Six", 3, 1),
        ("routing", "Kid 2", 6, 1),
        ("stretch-warp", "Follow", 3, 1),
        ("tempo-meter", "Synth", 3, 1),
    ] {
        let path = base.join(format!("{name}.zproj"));
        if !path.is_dir() {
            println!("SKIPPED: {name} is missing from the oracle corpus");
            continue;
        }
        let mut session = Session::open(&path).unwrap();
        // The corpus's own histories are of an older format and are ignored: two edits that leave
        // the document as it was are what there is to undo.
        let renamed = (session.project.tracks().into_iter())
            .find(|t| session.project.track_name(*t) == track)
            .unwrap();
        session.project.set_track_name(renamed, "Renamed");
        session.project.set_track_name(renamed, track);
        let p = &session.project;
        let before = super::document(p);
        let description = read_project(p, json!({"tool":"describe_project"}));
        let project = &description["project"];
        assert_eq!(project["sample_rate_hz"], p.sample_rate());
        let all_tracks = project["tracks"].as_array().unwrap();
        assert_eq!(all_tracks.len(), tracks, "{name}");
        let chosen = all_tracks.iter().find(|row| row["name"] == track).unwrap();
        let id = &chosen["track_id"];
        assert_eq!(
            read_project(p, json!({"tool":"describe_track", "track_id":id}))["track"],
            *chosen
        );
        assert_eq!(chosen["clips"].as_array().unwrap().len(), clips, "{name}");
        assert_eq!(
            read_project(p, json!({"tool":"list_tracks"}))["tracks"]
                .as_array()
                .unwrap()
                .len(),
            tracks
        );

        let colour = &chosen["colour_argb"];
        let search = read_project(
            p,
            json!({"tool":"find", "query":{"kind":"track_colour","argb":colour}}),
        );
        assert!(
            search["matches"]
                .as_array()
                .unwrap()
                .iter()
                .any(|m| m["track"]["track_id"] == *id)
        );
        let mix = read_project(p, json!({"tool":"check_mix"}));
        assert_eq!(mix["mix"]["metering_available"], false);
        assert_eq!(mix["mix"]["instrument_status_available"], false);
        // A plain track without devices is no issue: the corpus projects are all sound mixes.
        assert!(
            mix["mix"]["issues"]
                .as_array()
                .unwrap()
                .iter()
                .all(|m| m["kind"] != "empty_fx_tree" && m["kind"] != "no_instrument"),
            "{name}: {mix}"
        );

        let history = read_project(p, json!({"tool":"history_summary"}));
        assert_eq!(history["undo"].as_array().unwrap().len(), 2, "{name}");
        assert_eq!(
            history["undo"][0]["summary"],
            format!("Rename \"Renamed\" to \"{track}\"")
        );
        assert_eq!(history["redo"], json!([]));

        let mut shell = ShellModel::load(None);
        let custom = KeyPress::from_description("ctrl + option + F12").unwrap();
        shell.keymap.add(commands::UNDO, custom);
        let facts = command_state::gather(p, &ViewState::default(), false, KeyFocus::Lanes);
        let names = NameContext::default();
        let enabled = |id| command_state::enabled(id, &facts);
        let command_list = reply(
            p,
            json!({"tool":"list_commands"}),
            ReadContext {
                commands: Some(CommandContext {
                    shell: &shell,
                    names: &names,
                    enabled: &enabled,
                }),
                ..ReadContext::default()
            },
        );
        let undo = command_list["commands"]
            .as_array()
            .unwrap()
            .iter()
            .find(|cmd| cmd["id"] == commands::UNDO.0)
            .unwrap();
        assert_eq!(undo["enabled"], true);
        assert!(
            undo["keys"]
                .as_array()
                .unwrap()
                .contains(&json!(custom.description()))
        );

        match name {
            "tempo-meter" => {
                assert_eq!(
                    project["tempo"][1],
                    json!({"beat":8.0,"bpm":140.0,"ramp_from_previous":true})
                );
                assert_eq!(
                    project["meter"][2],
                    json!({"bar":6,"numerator":7,"denominator":8})
                );
                assert_eq!(project["markers"][1]["length_seconds"], 2.0);
                assert_eq!(chosen["clips"][0]["kind"], "midi");
            }
            "routing" => {
                let folder = all_tracks.iter().find(|t| t["name"] == "Folder").unwrap();
                let bus = all_tracks
                    .iter()
                    .find(|t| t["name"] == "Reverb bus")
                    .unwrap();
                assert_eq!(folder["folder"], true);
                assert_eq!(chosen["routing"]["parent_track_id"], folder["track_id"]);
                assert_eq!(
                    chosen["routing"]["sends"][0]["destination"]["track_id"],
                    bus["track_id"]
                );
            }
            "fx-chains" => {
                let result = read_project(
                    p,
                    json!({"tool":"find", "query":{"kind":"device","text":"EQ"}}),
                );
                let matches = result["matches"].as_array().unwrap();
                assert_eq!(matches.len(), 1);
                let device_id = &matches[0]["device"]["device_id"];
                let device =
                    read_project(p, json!({"tool":"describe_device","device_id":device_id}));
                assert_eq!(device["device"]["track_id"], *id);
                let found = read_project(
                    p,
                    json!({"tool":"find","query":{"kind":"parameter","text":"B2Gain"}}),
                );
                assert_eq!(found["matches"][0]["parameter"]["stored"], 6.0);
                let found = read_project(
                    p,
                    json!({"tool":"find","query":{"kind":"clip","text":"tOnE"}}),
                );
                assert_eq!(found["matches"][0]["clip"]["length_seconds"], 3.0);
                assert_eq!(
                    chosen["fx_trees"][0]["devices"].as_array().unwrap().len(),
                    5
                );
                assert!(
                    chosen["fx_trees"][0]["layout"]
                        .to_string()
                        .contains("parallel")
                );
            }
            "comps" => assert_eq!(chosen["clips"][0]["kind"], "comp"),
            "multichannel" => assert_eq!(chosen["channels"], 6),
            _ => {}
        }
        assert_eq!(super::document(p), before, "{name}");
        assert_eq!(p.graph().history_steps(), (2, 0), "{name}");
    }
}

struct TestDevices;

impl DeviceFactory for TestDevices {
    fn create(&mut self, request: &DeviceRequest<'_>) -> PluginResult<Box<dyn PluginInstance>> {
        match request {
            DeviceRequest::Hosted { plugin } if plugin.id == "test.gain" => {
                Ok(Box::new(FakeGain::new()))
            }
            _ => Err(PluginError::NotFound("test missing plugin".into())),
        }
    }
}

#[test]
fn check_mix_uses_latched_levels_and_follows_routing_without_mutating_the_project() {
    use zonus_app_core::metering_state::TrackMeterSource;
    use zonus_engine::track_params::TrackParams;

    let mut p = Project::new();
    p.ensure_master_track();
    let master = p.master_track().unwrap();
    let group = p.add_track("Disconnected group", Uuid::nil());
    let child = p.add_track("Child", group);
    let muted = p.add_track("Muted", Uuid::nil());
    p.graph_mut().set(group, key::MASTER_SEND, false);
    p.set_track_muted(muted, true);
    assert_eq!(
        p.add_send(muted, group, 1.0, true, 0.0, SendChannels::default()),
        0
    );
    let synth = p.add_track("Synth", Uuid::nil());
    let external = p.add_track("External", Uuid::nil());
    for track in [synth, external] {
        assert!(!p.add_midi_clip_box(track, &MidiClip::default()).is_nil());
    }
    p.set_track_midi_output(external, "Hardware synth");
    let empty_tree = p.add_fx_tree(muted, PathPoint::PrePan, PathPoint::PostFader, 1.0);
    let disabled_tree = p.add_fx_tree(group, PathPoint::PrePan, PathPoint::PrePan, 1.0);
    p.set_fx_tree_enabled(disabled_tree, false);
    // No device runtime is attached here, so no instrument runs: the MIDI track without an output
    // port is the one left silent.
    let without_instrument = tracks_without_instrument(&p);
    assert_eq!(without_instrument, [synth]);
    let gain = p.add_plugin_effect(child, &PluginRef::new("clap", "test.gain", "Test Gain"));
    let missing = p.add_plugin_effect(child, &PluginRef::new("clap", "test.missing", "Missing"));
    p.set_effect_param(gain, "gain", 0.25);
    p.set_device_sidechain_source(gain, 0, muted, 1);

    let options = BuildOptions {
        sample_rate: 48000.0,
        block: 128,
        final_quality: false,
    };
    let (_tracks, devices) = build_tracks_with_devices(
        &mut p,
        &options,
        &mut MediaCache::default(),
        &mut TestDevices,
    );
    let mut meters = MeteringState::default();
    let params = TrackParams::default();
    params.meter.measure(&[[1.25], [0.0]], 1);
    let silent = LevelMeter::default();
    meters.update(
        &silent,
        &silent,
        &[TrackMeterSource {
            id: child,
            params: &params,
            gain_reduction_db: None,
        }],
        Some(master),
    );

    let before = super::document(&p);
    let history = p.graph().history_steps();
    let context = || ReadContext {
        devices: Some(&devices),
        metering: Some(&meters),
        tracks_without_instrument: Some(&without_instrument),
        ..ReadContext::default()
    };
    let result = reply(&p, json!({"tool":"check_mix"}), context());
    assert_eq!(result["mix"]["metering_available"], true);
    assert_eq!(result["mix"]["device_status_available"], true);
    let issues = result["mix"]["issues"].as_array().unwrap();
    for issue in [
        json!({"kind":"clipping","track_id":child,"channels":[0],"peak_linear":1.25}),
        json!({"kind":"no_output","track_id":child}),
        json!({"kind":"no_output","track_id":group}),
        json!({"kind":"muted_with_sends","track_id":muted}),
        json!({"kind":"empty_fx_tree","track_id":muted,"tree_id":empty_tree}),
        json!({"kind":"no_instrument","track_id":synth}),
    ] {
        assert!(issues.contains(&issue), "{issue} in {issues:?}");
    }
    assert_eq!(result["mix"]["instrument_status_available"], true);
    // Only the enabled extra tree counts; the default trees are plain inserts even when empty.
    assert_eq!(
        issues
            .iter()
            .filter(|i| i["kind"] == "empty_fx_tree")
            .count(),
        1,
        "{issues:?}"
    );
    assert!(
        !issues
            .iter()
            .any(|i| i["track_id"] == json!(external) && i["kind"] == "no_instrument")
    );
    assert!(
        issues
            .iter()
            .any(|i| i["kind"] == "missing_device" && i["device_id"] == json!(missing))
    );
    assert_eq!(reply(&p, json!({"tool":"check_mix"}), context()), result);

    let result = reply(
        &p,
        json!({"tool":"describe_device","device_id":gain}),
        context(),
    );
    let param = &result["device"]["parameters"][0];
    assert_eq!(param["id"], "gain");
    assert_eq!(param["min"], 0.0);
    assert_eq!(param["max"], 2.0);
    assert_eq!(param["current"], 0.5);
    assert_eq!(param["stored"], 0.25);
    assert_eq!(
        result["device"]["device"]["sidechains"][0]["source_track_id"],
        json!(muted)
    );
    assert_eq!(super::document(&p), before);
    assert_eq!(p.graph().history_steps(), history);
}

#[test]
fn history_reports_the_original_names_and_read_tools_refuse_unknown_ids() {
    let mut p = Project::new();
    let id = p.add_track("Before", Uuid::nil());
    p.set_track_name(id, "After");
    p.undo();
    let history = read_project(&p, json!({"tool":"history_summary"}));
    assert_eq!(
        history["redo"][0]["summary"],
        "Rename \"Before\" to \"After\""
    );
    // The values a new box starts with belong to its Add, not to separate changes.
    let added: Vec<_> = history["undo"][0]["changes"]
        .as_array()
        .unwrap()
        .iter()
        .map(|change| change["description"].as_str().unwrap())
        .collect();
    assert_eq!(added[0], "Add track \"Before\"");
    assert!(
        added.iter().all(|d| !d.contains("on track \"Before\"")),
        "{added:?}"
    );
    assert!(!added.iter().any(|d| d.starts_with("Rename")), "{added:?}");

    let id = Uuid::new_v4();
    assert_eq!(
        read(
            &p,
            ReadRequest::DescribeTrack { track_id: id },
            ReadContext::default()
        ),
        Err(AgentError::UnknownTrack { track_id: id })
    );
    assert_eq!(
        read(
            &p,
            ReadRequest::DescribeDevice { device_id: id },
            ReadContext::default()
        ),
        Err(AgentError::UnknownDevice { device_id: id })
    );
}
