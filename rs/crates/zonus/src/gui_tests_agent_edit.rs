use serde_json::{Value, json};
use zonus_agent_protocol::{AgentError, EditingResult, ImportResponse, ProjectFileResponse};

use super::*;

struct AgentFixture {
    f: Fixture,
    settings: TestDirectory,
    dir: std::path::PathBuf,
    woken: mpsc::Receiver<()>,
    token: String,
}

impl AgentFixture {
    fn new() -> Self {
        let settings = TestDirectory::new();
        let dir = settings.0.join(ENDPOINT_DIR);
        let mut f = Fixture::with_model(ShellModel::load(Some(&settings.0)));
        let woken = install_waker(&mut f);
        f.with(|app, host| app.set_agent_enabled(host, true))
            .unwrap();
        let token = token(&dir);
        Self {
            f,
            settings,
            dir,
            woken,
            token,
        }
    }

    fn send_and_pump(&mut self, request: Value) -> impl BufRead + use<> {
        let wire = call(Some(&self.token), serde_json::from_value(request).unwrap());
        let reply = send(&self.dir, &wire);
        pump(&mut self.f, &self.woken);
        reply
    }

    fn request(&mut self, request: Value) -> Reply {
        let approval = match request["tool"].as_str() {
            Some("remove_device" | "remove_send") if self.f.app.agent_session.is_none() => Some(1),
            Some("save_preset" | "create_macro") => Some(1),
            _ => None,
        };
        let reply = self.send_and_pump(request);
        if let Some(approval) = approval
            && !self.f.app.questions.is_empty()
        {
            self.f.s.answers.push_back(Some(approval));
            self.f.answer_questions();
        }
        receive(reply)
    }

    fn edit(&mut self, request: Value) -> EditingResult {
        let reply = self.request(request.clone());
        let Reply::Ok {
            result: ReplyBody::Editing(result),
        } = reply
        else {
            panic!("{request}: {reply:?}");
        };
        result
    }

    fn document(&self) -> String {
        use zonus_box::{Object, Value, json};
        // Undoing a first write leaves a Void property. BoxData reads it as absent.
        let boxes: Value = self
            .f
            .app
            .session
            .project
            .graph()
            .all_boxes()
            .map(|b| {
                let props: Object = b
                    .properties()
                    .filter(|(_, value)| !value.is_void())
                    .map(|(key, value)| (key, value.clone()))
                    .collect();
                Object::new()
                    .with("id", b.id().to_string())
                    .with("type", b.box_type())
                    .with("props", props)
                    .into()
            })
            .collect();
        json::to_string(&boxes, json::Spacing::Pretty)
    }

    fn steps(&self) -> (usize, usize) {
        self.f.app.session.project.graph().history_steps()
    }

    fn one_step(&mut self, request: Value, check: impl FnOnce(&Self, &EditingResult)) {
        let before = self.document();
        let (undo, _) = self.steps();
        let result = self.edit(request.clone());
        assert!(result.changed, "{request}");
        assert_eq!(self.steps(), (undo + 1, 0), "{request}");
        check(self, &result);
        self.f.command(commands::UNDO);
        assert!(
            self.document() == before,
            "undo failed to restore the document after {request}"
        );
    }
}

#[test]
fn agent_creates_imports_and_saves_a_folder_without_dialogs() {
    let mut a = AgentFixture::new();
    assert!(matches!(
        a.request(json!({"tool":"new_project"})),
        Reply::Ok {
            result: ReplyBody::ProjectFile(ProjectFileResponse::NewProject { .. })
        }
    ));

    let first = a.settings.0.join("kick.wav");
    let missing = a.settings.0.join("missing.wav");
    let second = a.settings.0.join("snare.wav");
    let rate = a.f.app.audio.rate();
    for path in [&first, &second] {
        super::super::import::tone(path, rate as u32);
    }
    let request = json!({
        "tool": "import_audio", "paths": [first, missing, second], "position_seconds": 2.0
    });
    let (undo_before, _) = a.steps();
    for attempt in 0..2 {
        let reply = a.send_and_pump(request.clone());
        super::super::import::finish_import(&mut a.f);
        let Reply::Ok {
            result: ReplyBody::Import(ImportResponse::ImportAudio { imported, failures }),
        } = receive(reply)
        else {
            panic!("expected an import result");
        };
        assert_eq!(failures.len(), 1);
        assert_eq!(failures[0].path, missing.to_str().unwrap());
        assert_eq!(imported.len(), 2);
        let project = &a.f.app.session.project;
        for (item, path) in imported.iter().zip([&first, &second]) {
            assert_eq!(item.path, path.to_str().unwrap());
            assert_eq!(project.clip_ids(item.track_id), vec![item.clip_id]);
            assert_eq!(
                zonus_model::boxtime::start(
                    project.graph().get_box(item.clip_id).unwrap(),
                    &project.time_conv(),
                ),
                (2.0 * rate) as i64,
            );
        }
        assert_eq!(a.steps(), (undo_before + 1, 0));
        if attempt == 0 {
            a.f.command(commands::UNDO);
            assert_eq!(a.steps(), (undo_before, 1));
            assert_eq!(a.f.app.session.project.tracks().len(), 1);
        }
    }
    assert!(matches!(
        a.request(json!({"tool":"new_project"})),
        Reply::Error {
            error: Failure::Refused {
                error: AgentError::UnsavedChanges
            }
        }
    ));

    let occupied = a.settings.0.join("occupied");
    std::fs::create_dir(&occupied).unwrap();
    let keep = occupied.join("keep.txt");
    std::fs::write(&keep, "keep").unwrap();
    assert!(matches!(
        a.request(json!({"tool":"save_project", "folder": occupied})),
        Reply::Error {
            error: Failure::Refused {
                error: AgentError::InvalidEdit { .. }
            }
        }
    ));
    assert_eq!(std::fs::read_to_string(keep).unwrap(), "keep");

    let folder = a.settings.0.canonicalize().unwrap().join("Band.zproj");
    let reply = a.send_and_pump(json!({"tool":"save_project", "folder": folder}));
    a.f.with(|app, host| app.finish_saving(host));
    assert_eq!(
        receive(reply),
        Reply::Ok {
            result: ReplyBody::ProjectFile(ProjectFileResponse::SaveProject {
                folder: folder.to_str().unwrap().into(),
            })
        }
    );
    assert!(!a.f.app.session.is_dirty());
    assert!(matches!(
        a.request(json!({"tool":"save_project", "folder": folder})),
        Reply::Ok {
            result: ReplyBody::ProjectFile(ProjectFileResponse::SaveProject { .. })
        }
    ));
    assert!(matches!(
        a.request(json!({"tool":"new_project"})),
        Reply::Ok {
            result: ReplyBody::ProjectFile(ProjectFileResponse::NewProject { .. })
        }
    ));
    assert!(a.f.app.questions.is_empty());
    assert_eq!(a.f.app.session.project.tracks().len(), 1);
    a.f.app.open_path(&folder).unwrap();
    let restored = &a.f.app.session.project;
    assert_eq!(restored.tracks().len(), 3);
    assert!(restored.missing_media().is_empty());
}

#[test]
fn track_and_mixer_tools_each_undo_to_the_same_document() {
    let mut a = AgentFixture::new();
    let p = &mut a.f.app.session.project;
    let drums = p.add_track("Drums", Uuid::nil());
    let bass = p.add_track("Bass", Uuid::nil());
    let bus = p.add_track("Bus", Uuid::nil());
    a.one_step(
        json!({"tool":"add_track", "name":"New", "parent_id":drums}),
        |a, result| {
            let p = &a.f.app.session.project;
            let new = result.created_ids[0];
            assert_eq!(p.track_name(new), "New");
            assert_eq!(p.parent_of(new), drums);
            assert!(p.tracks().windows(2).any(|pair| pair == [drums, new]));
        },
    );
    a.one_step(
        json!({"tool":"move_track", "track_id":bass,"index":1}),
        |a, _| {
            assert_eq!(a.f.app.session.project.tracks()[1], bass);
        },
    );
    a.one_step(
        json!({"tool":"group_tracks","name":"Folder","track_ids":[bass, drums]}),
        |a, result| {
            let p = &a.f.app.session.project;
            let folder = result.created_ids[0];
            assert!(
                p.tracks()
                    .windows(3)
                    .any(|ids| ids == [folder, drums, bass])
            );
            assert_eq!(p.parent_of(bass), folder);
            assert_eq!(p.parent_of(drums), folder);
        },
    );
    for args in [
        json!({"tool":"set_track_colour","track_id":drums,"argb":4294901760u32}),
        json!({"tool":"set_track_volume","track_id":drums,"gain":0.5}),
        json!({"tool":"set_track_pan","track_id":drums,"pan":0.5}),
        json!({"tool":"set_track_mute","track_id":drums,"muted":true}),
        json!({"tool":"set_track_solo","track_id":drums,"soloed":true}),
    ] {
        a.one_step(args, |_, _| {});
    }
    let add = json!({"tool":"add_send","track_id":drums,"destination":{"kind":"track","track_id":bus},"gain":0.5,"pan":0});
    a.one_step(add.clone(), |a, _| {
        assert_eq!(a.f.app.session.project.sends(drums)[0].target, bus);
    });
    a.edit(add);
    a.one_step(
        json!({"tool":"set_send","track_id":drums,"destination":{"kind":"track","track_id":bus},"gain":0.25,"pan":0.5,"tap":"pre_fx","muted":true}),
        |a, _| {
            let sends = a.f.app.session.project.sends(drums);
            assert_eq!((sends[0].gain, sends[0].pan, sends[0].tap, sends[0].mute), (0.25, 0.5, 2, true));
        },
    );
    a.one_step(
        json!({"tool":"remove_send","track_id":drums,"destination":{"kind":"track","track_id":bus}}),
        |a, _| {
            assert!(a.f.app.session.project.sends(drums).is_empty());
        },
    );

    let p = &mut a.f.app.session.project;
    p.set_output_bus_layout(&[zonus_model::bus_layout::LogicalBus {
        name: "Monitor".into(),
        width: 2,
    }]);
    let hardware = json!({"kind":"hardware","bus":"Monitor"});
    let channels = json!({"source_first":0,"source_count":1,"destination_first":1});
    let add = json!({"tool":"add_send","track_id":drums,"destination":hardware,
        "channels":channels,"tap":"pre_fx","gain":0.5,"pan":0.0});
    a.one_step(add.clone(), |a, _| {
        let sends = a.f.app.session.project.hw_sends(drums);
        assert_eq!(
            (sends[0].tap, sends[0].src_count, sends[0].dst_first),
            (2, 1, 1)
        );
    });
    a.edit(add);
    a.one_step(
        json!({"tool":"set_send","track_id":drums,"destination":hardware,
        "channels":channels,"phase_inverted":true}),
        |a, _| {
            assert!(a.f.app.session.project.hw_sends(drums)[0].phase);
        },
    );
    a.one_step(
        json!({"tool":"remove_send","track_id":drums,"destination":hardware,
        "channels":channels}),
        |a, _| {
            assert!(a.f.app.session.project.hw_sends(drums).is_empty());
        },
    );

    let before = a.document();
    let steps = a.steps();
    assert!(matches!(
        a.request(json!({"tool":"move_track","track_id":drums,"index":1,"parent_id":drums})),
        Reply::Error {
            error: Failure::Refused {
                error: AgentError::InvalidEdit { .. }
            }
        }
    ));
    assert_eq!(a.steps(), steps);
    assert!(a.document() == before);
}

#[test]
fn template_and_clip_tools_each_undo_to_the_same_document() {
    let mut a = AgentFixture::new();
    let library = a.settings.0.join("templates");
    std::fs::create_dir(&library).unwrap();
    a.f.app.fx.templates.set_folder(library.clone());
    let p = &mut a.f.app.session.project;
    let track = p.add_track("Template Source", Uuid::nil());
    let value = p.track_template_to_value(&[track], "Fixture track", &[]);
    let file = zonus_model::track_template::file_for(&library, "Fixture track");
    zonus_model::track_template::write_file(&file, &value).unwrap();
    a.one_step(
        json!({"tool":"add_track_from_template","name":"Fixture track"}),
        |a, result| {
            assert_eq!(
                a.f.app.session.project.track_name(result.created_ids[0]),
                "Template Source"
            );
        },
    );

    let wav = a.settings.0.join("clicks.wav");
    super::super::tempo_detect::clicks(&wav, a.f.app.audio.rate() as u32, 100.0, 3.0);
    a.f.s.files.push_back(vec![wav]);
    a.f.command(commands::IMPORT_AUDIO);
    super::super::import::finish_import(&mut a.f);
    let p = &a.f.app.session.project;
    let clip = p
        .tracks()
        .iter()
        .flat_map(|t| p.clip_ids(*t))
        .next()
        .unwrap();
    a.edit(json!({"tool":"move_clip","clip_id":clip,"position_seconds":0.472}));
    for args in [
        json!({"tool":"normalize_clip","clip_id":clip}),
        json!({"tool":"reverse_clip","clip_id":clip}),
        json!({"tool":"quantize_clip","clip_id":clip}),
        json!({"tool":"split_clip","clip_id":clip,"position_seconds":1.0}),
        json!({"tool":"move_clip","clip_id":clip,"position_seconds":2.0}),
        json!({"tool":"set_clip_fades","clip_id":clip,"fade_in_seconds":0.1,"fade_out_seconds":0.2}),
    ] {
        a.one_step(args, |_, _| {});
    }
    a.edit(json!({"tool":"set_clip_fades","clip_id":clip,"fade_in_seconds":0.1,"fade_out_seconds":0.2}));
    a.one_step(
        json!({"tool":"remove_clip_fades","clip_id":clip}),
        |_, _| {},
    );
}

#[test]
fn midi_tools_write_notes_and_keep_each_edit_in_one_undo_step() {
    let mut a = AgentFixture::new();
    a.f.command(commands::ADD_TRACK);
    let track = a.f.app.view.selected_track().unwrap();
    let notes = json!([{"start_tick":480,"length_ticks":120,"pitch":68,"velocity":91,"channel":2}]);
    let create = json!({"tool":"add_midi_clip","track_id":track,"name":"Hook","start_tick":960,"length_ticks":1920,"notes":notes});
    a.one_step(create.clone(), |a, result| {
        let midi =
            a.f.app
                .session
                .project
                .midi_clip(result.created_ids[0])
                .unwrap();
        assert_eq!(midi.name, "Hook");
        assert_eq!(midi.timeline_start_tick, 960);
        assert_eq!(midi.notes()[0].note_number, 68);
    });
    let clip = a.edit(create).created_ids[0];
    a.one_step(
        json!({"tool":"set_midi_notes","clip_id":clip,"notes":[
            {"start_tick":0,"length_ticks":480,"pitch":60,"velocity":92,"channel":1}
        ]}),
        |a, _| {
            let midi = a.f.app.session.project.midi_clip(clip).unwrap();
            assert_eq!(midi.notes().len(), 1);
            assert_eq!(midi.notes()[0].note_number, 60);
            assert_eq!(midi.window_length_ticks, 1920);
        },
    );
}

#[test]
fn registry_edits_and_macros_respect_enablement_and_confirmation() {
    let mut a = AgentFixture::new();
    let delete = commands::DELETE_TRACK.0;
    assert_eq!(
        a.request(json!({"tool":"run_command","id":delete})),
        Reply::Error {
            error: Failure::Refused {
                error: AgentError::CommandDisabled { id: delete }
            }
        }
    );
    let add = commands::ADD_TRACK.0;
    let before = a.document();
    let steps = a.steps();
    let macro_id = a
        .edit(json!({"tool":"create_macro","name":"Add two tracks","steps":[add,add]}))
        .command_id
        .unwrap();
    assert_eq!(a.steps(), steps);
    assert!(a.document() == before);
    let settings = ShellModel::load(Some(&a.settings.0));
    assert_eq!(
        settings
            .macros
            .find(commands::CommandId(macro_id))
            .unwrap()
            .steps
            .len(),
        2
    );

    let count = a.f.app.session.project.num_tracks();
    a.one_step(json!({"tool":"run_command","id":macro_id}), |a, _| {
        assert_eq!(a.f.app.session.project.num_tracks(), count + 2);
    });
    a.f.command(commands::ADD_TRACK);
    let first = a.f.app.view.selected_track().unwrap();
    a.f.command(commands::ADD_TRACK);
    let second = a.f.app.view.selected_track().unwrap();
    a.f.app.view.toggle_track_selection(first);
    let macro_id = a
        .edit(json!({"tool":"create_macro","name":"Delete selected","steps":[delete]}))
        .command_id
        .unwrap();
    assert_eq!(
        a.request(json!({"tool":"run_command","id":macro_id})),
        Reply::Error {
            error: Failure::Refused {
                error: AgentError::CommandRequiresConfirmation { id: macro_id }
            }
        }
    );

    let before = a.document();
    let (undo, _) = a.steps();
    let reply = a.send_and_pump(json!({"tool":"run_command","id":delete}));
    assert!(a.document() == before);
    a.f.app.view.select_track(None);
    a.f.s.answers.push_back(Some(1));
    a.f.answer_questions();
    assert_eq!(
        receive(reply),
        Reply::Ok {
            result: ReplyBody::Editing(EditingResult {
                changed: true,
                command_id: Some(delete),
                ..EditingResult::default()
            })
        }
    );
    assert_eq!(a.steps(), (undo + 1, 0));
    let p = &a.f.app.session.project;
    assert!(!p.graph().contains(first) && !p.graph().contains(second));
    a.f.command(commands::UNDO);
    assert!(a.document() == before);
}

#[test]
fn device_edits_validate_parameters_and_preserve_undo() {
    let Some((bundle, root)) = super::super::preset_bundles::isolated(
        "device_edits_validate_parameters_and_preserve_undo",
    ) else {
        return;
    };
    let mut a = AgentFixture::new();
    let library = zonus_plugin_host::clap::ClapLibrary::open(&bundle).unwrap();
    a.f.app.audio.use_device_bundle(&bundle).unwrap();
    a.f.app
        .fx
        .panel
        .set_registry(super::super::super::fx::device_registry(&[&library]));
    a.f.app.refresh_plugin_menu();
    a.f.command(commands::ADD_TRACK);
    let track = a.f.app.view.selected_track().unwrap();
    let insert = json!({"tool":"insert_device","track_id":track,"device_type_id":"gain"});
    a.one_step(insert.clone(), |a, result| {
        assert_eq!(
            a.f.app
                .session
                .project
                .track_of_device(result.created_ids[0]),
            Some(track)
        );
    });
    let gain = a.edit(insert.clone()).created_ids[0];
    let other = a.edit(insert).created_ids[0];

    let before = a.document();
    let steps = a.steps();
    assert_eq!(
        a.request(json!({"tool":"set_param","device_id":gain,"param_id":"gain","value":-1.0})),
        Reply::Error {
            error: Failure::Refused {
                error: AgentError::ParamOutOfRange {
                    device_id: gain,
                    param_id: "gain".into(),
                }
            }
        }
    );
    assert_eq!(
        a.request(json!({"tool":"set_param","device_id":gain,"param_id":"missing","value":0.0})),
        Reply::Error {
            error: Failure::Refused {
                error: AgentError::UnknownParameter {
                    device_id: gain,
                    param_id: "missing".into(),
                }
            }
        }
    );
    assert_eq!(a.steps(), steps);
    assert!(a.document() == before);
    let set = json!({"tool":"set_param","device_id":gain,"param_id":"gain","value":0.5});
    a.one_step(set.clone(), |a, _| {
        let p = &a.f.app.session.project;
        assert_eq!(
            p.graph()
                .get_box(gain)
                .unwrap()
                .get("param.gain")
                .to_double(),
            0.5
        );
    });
    a.one_step(
        json!({"tool":"set_device_bypass","device_id":gain,"bypassed":true}),
        |_, _| {},
    );
    a.one_step(
        json!({"tool":"move_device","device_id":gain,"after_device_id":other}),
        |a, _| {
            assert_eq!(
                a.f.app.session.project.chain_order(track),
                vec![other, gain]
            );
        },
    );
    a.one_step(json!({"tool":"remove_device","device_id":other}), |a, _| {
        assert!(!a.f.app.session.project.graph().contains(other));
    });
    a.edit(set);
    let save = json!({"tool":"save_preset","device_id":gain,"name":"Agent gain"});
    a.one_step(save.clone(), |a, _| {
        assert_eq!(
            a.f.app.session.project.device_preset_name(gain),
            "Agent gain"
        );
    });
    assert!(root.join("gain/Agent gain.json").is_file());
    assert!(matches!(
        a.request(save),
        Reply::Error {
            error: Failure::Refused { .. }
        }
    ));
    a.edit(json!({"tool":"set_param","device_id":gain,"param_id":"gain","value":1.0}));
    a.one_step(
        json!({"tool":"load_preset","device_id":gain,"name":"Agent gain","user":true}),
        |a, _| {
            let p = &a.f.app.session.project;
            assert_eq!(p.device_preset_name(gain), "Agent gain");
            let gain = p
                .graph()
                .get_box(gain)
                .unwrap()
                .get("param.gain")
                .to_double();
            assert!((gain - 0.5).abs() < 1e-6, "preset gain: {gain}");
        },
    );
}

#[path = "gui_tests_agent_devices.rs"]
mod devices;
