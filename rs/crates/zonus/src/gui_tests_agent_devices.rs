//! AI-21 through the endpoint: device types, placed inserts, replacement, batches and files.

use zonus_agent_protocol::{BatchResult, DeviceDescription, DeviceType, ReadResponse};
use zonus_model::plugin::PluginRef;
use zonus_model::schema::key;

use super::super::super::rig::{block, import_dc, peak, play_capture, scratch, speakers};
use super::*;

/// The fixture with the built-in devices running and a track selected, or None without the bundle
/// (or in the parent of the isolated run).
fn with_devices(test: &str) -> Option<(AgentFixture, Uuid)> {
    let (bundle, _) = super::super::super::preset_bundles::isolated(test)?;
    let mut a = AgentFixture::new();
    let library = zonus_plugin_host::clap::ClapLibrary::open(&bundle).unwrap();
    a.f.app.audio.use_device_bundle(&bundle).unwrap();
    a.f.app
        .fx
        .panel
        .set_registry(super::super::super::super::fx::device_registry(&[&library]));
    a.f.app.refresh_plugin_menu();
    a.f.with(|app, _| app.adopt_engine()).unwrap();
    a.f.command(commands::ADD_TRACK);
    let track = a.f.app.view.selected_track().unwrap();
    Some((a, track))
}

impl AgentFixture {
    fn exact(&self) -> String {
        self.f.app.session.project.graph().write_to_string()
    }

    fn chain(&self, track: Uuid) -> Vec<Uuid> {
        self.f.app.session.project.chain_order(track)
    }

    fn insert(&mut self, track: Uuid, id: &str) -> Uuid {
        self.edit(json!({"tool":"insert_device","track_id":track,"device_type_id":id}))
            .created_ids[0]
    }

    fn param(&self, device: Uuid, id: &str) -> f64 {
        let project = &self.f.app.session.project;
        let device = project.graph().get_box(device).unwrap();
        device.get(&format!("param.{id}")).to_double()
    }

    fn describe(&mut self, device: Uuid) -> DeviceDescription {
        let reply = self.request(json!({"tool":"describe_device","device_id":device}));
        let Reply::Ok {
            result: ReplyBody::Read(read),
        } = reply
        else {
            panic!("{reply:?}");
        };
        let ReadResponse::DescribeDevice { device } = *read else {
            panic!("{read:?}");
        };
        device
    }

    fn types(&mut self, request: Value) -> (Vec<DeviceType>, usize) {
        let reply = self.request(request);
        let size = serde_json::to_string(&reply).unwrap().len();
        let Reply::Ok {
            result: ReplyBody::Read(read),
        } = reply
        else {
            panic!("{reply:?}");
        };
        let ReadResponse::ListDeviceTypes { device_types } = *read else {
            panic!("{read:?}");
        };
        (device_types, size)
    }

    fn refused(&mut self, request: Value) -> AgentError {
        let (before, steps) = (self.exact(), self.steps());
        let reply = self.request(request.clone());
        assert_eq!(self.exact(), before, "{request}");
        assert_eq!(self.steps(), steps, "{request}");
        assert!(self.f.app.questions.is_empty(), "{request} asked");
        match reply {
            Reply::Error {
                error: Failure::Refused { error },
            } => error,
            reply => panic!("{request}: {reply:?}"),
        }
    }

    /// Sends a request that asks, answers with button `answer`, and returns the question's text.
    fn asked(&mut self, request: Value, answer: usize) -> (String, Reply) {
        let before = self.exact();
        let reply = self.send_and_pump(request);
        assert_eq!(self.f.app.questions.len(), 1);
        assert_eq!(self.exact(), before, "nothing changes before the answer");
        let text = self.f.s.alerts.last().unwrap().text.clone();
        self.f.s.answers.push_back(Some(answer));
        self.f.answer_questions();
        (text, receive(reply))
    }
}

fn batch(reply: Reply) -> BatchResult {
    match reply {
        Reply::Ok {
            result: ReplyBody::Batch(result),
        } => result,
        reply => panic!("{reply:?}"),
    }
}

#[test]
fn a_missing_device_in_a_chain_is_replaced_by_two() {
    let Some((mut a, track)) = with_devices("a_missing_device_in_a_chain_is_replaced_by_two")
    else {
        return;
    };
    let source = a.f.app.session.project.add_track("Kick", Uuid::nil());
    let first = a.insert(track, "gain");
    let last = a.insert(track, "gain");
    // A plug-in this machine does not have, muted, with a mix, a sidechain and two envelopes.
    let p = &mut a.f.app.session.project;
    let missing = p.add_plugin_effect_at(
        track,
        &PluginRef::new("clap", "gone", "Gone"),
        first,
        zonus_model::project::FxPlacement::SerialAfter,
        Uuid::nil(),
    );
    p.set_effect_bypassed(missing, true);
    p.set_effect_mix(missing, 0.5);
    p.set_device_sidechain_source(missing, 0, source, 1);
    let drive = p.add_automation_lane(missing, "param.7");
    p.add_automation_lane(missing, "param.8");
    p.set_automation_points(
        drive,
        vec![zonus_model::automation_curve::AutomationPoint::new(0, 0.75)],
    );
    a.f.with(|app, host| app.fx_edited(&mut host.h.ui));
    let described = a.describe(missing);
    assert!(described.device.missing_reason.is_some());
    assert_eq!(described.automation, ["7", "8"]);

    let before = a.exact();
    let (undo, _) = a.steps();
    let request = json!({"tool":"replace_device","device_id":missing,"devices":[
        {"device_type_id":"compressor","params":{"threshold":-30.0}},
        {"device_type_id":"gain","params":{"gain":0.5},"bypassed":false},
    ],"automation":[{"from":"7","to_device":1,"to":"gain"}],
      "sidechains":[{"from_input":0,"to_device":0,"to_input":0}]});
    let (question, reply) = a.asked(request, 1);
    assert!(question.contains("replace “Gone” from"), "{question}");
    let Reply::Ok {
        result: ReplyBody::Editing(result),
    } = reply
    else {
        panic!("{reply:?}");
    };
    let [squash, level] = result.created_ids[..] else {
        panic!("{result:?}");
    };
    let dropped = result.dropped.unwrap();
    assert_eq!(dropped.automation, ["8"]);
    assert_eq!(dropped.sidechains, []);
    assert_eq!(dropped.settings, ["mix"]);
    assert_eq!(a.steps(), (undo + 1, 0));
    assert_eq!(a.chain(track), [first, squash, level, last]);
    assert_eq!(a.param(squash, "threshold"), -30.0);
    assert_eq!(a.param(level, "gain"), 0.5);
    let bypassed = |a: &AgentFixture, id| {
        let device = a.f.app.session.project.graph().get_box(id).unwrap();
        device.get(key::BYPASS).to_bool()
    };
    assert!(bypassed(&a, squash), "the old device's bypass");
    assert!(!bypassed(&a, level), "the bypass asked for");
    assert_eq!(
        a.f.app.session.project.device_sidechain_source(squash, 0),
        source
    );
    let gain = a.describe(level);
    let range = gain.parameters.iter().find(|p| p.id == "gain").unwrap();
    let (min, max) = (range.min.unwrap(), range.max.unwrap());
    let points = a.f.app.session.project.automation_points(drive);
    assert_eq!(gain.automation, ["gain"]);
    assert!((points[0].value - (min + 0.75 * (max - min))).abs() < 1e-6);

    a.f.command(commands::UNDO);
    assert_eq!(a.exact(), before);
    a.f.command(commands::REDO);
    assert_eq!(a.chain(track), [first, squash, level, last]);
}

#[test]
fn a_replacement_keeps_its_place_in_a_parallel_branch_and_refuses_bad_maps() {
    let Some((mut a, track)) =
        with_devices("a_replacement_keeps_its_place_in_a_parallel_branch_and_refuses_bad_maps")
    else {
        return;
    };
    let dry = a.insert(track, "gain");
    let wet = a.insert(track, "gain");
    a.f.app
        .session
        .project
        .move_effect_parallel(track, wet, dry);
    a.f.with(|app, host| app.fx_edited(&mut host.h.ui));
    let layout = |a: &AgentFixture| {
        let p = &a.f.app.session.project;
        let tree = p.fx_tree_ids(track)[0];
        p.fx_layout(tree, &p.fx_order(tree))
    };
    use zonus_model::fx_tree::Kind;

    for (request, reason) in [
        (json!([]), "at least one"),
        (
            json!([{"device_type_id":"gain","params":{"gain":-1.0}}]),
            "from",
        ),
        (
            json!([{"device_type_id":"gain","params":{"none":0.0}}]),
            "no parameter",
        ),
    ] {
        let error = a.refused(json!({"tool":"replace_device","device_id":wet,"devices":request}));
        let AgentError::InvalidEdit { reason: said } = error else {
            panic!("{error:?}");
        };
        assert!(said.contains(reason), "{said}");
    }
    assert_eq!(
        a.refused(json!({"tool":"replace_device","device_id":wet,"devices":[{"device_type_id":"nothing"}]})),
        AgentError::UnknownDeviceType {
            device_type_id: "nothing".into()
        }
    );
    for map in [
        json!({"automation":[{"from":"gain","to_device":0,"to":"gain"}]}),
        json!({"sidechains":[{"from_input":0,"to_device":0,"to_input":0}]}),
    ] {
        let mut request = json!({"tool":"replace_device","device_id":wet,
            "devices":[{"device_type_id":"gain"}]});
        request
            .as_object_mut()
            .unwrap()
            .extend(map.as_object().unwrap().clone());
        assert!(matches!(a.refused(request), AgentError::InvalidEdit { .. }));
    }

    let (_, reply) = a.asked(
        json!({"tool":"replace_device","device_id":wet,
            "devices":[{"device_type_id":"gain"},{"device_type_id":"compressor"}]}),
        1,
    );
    assert!(matches!(reply, Reply::Ok { .. }), "{reply:?}");
    let root = layout(&a);
    let parallel = if root.kind == Kind::Parallel {
        &root
    } else {
        &root.children[0]
    };
    assert_eq!(parallel.kind, Kind::Parallel, "{root:?}");
    assert_eq!(parallel.children.len(), 2);
    assert_eq!(parallel.children[1].kind, Kind::Serial);
    assert_eq!(parallel.children[1].children.len(), 2);

    let (_, reply) = a.asked(
        json!({"tool":"replace_device","device_id":dry,"devices":[{"device_type_id":"gain"}]}),
        0,
    );
    assert_eq!(
        reply,
        Reply::Error {
            error: Failure::ConfirmationDeclined
        }
    );
}

#[test]
fn devices_are_listed_and_inserted_where_the_call_says() {
    let Some((mut a, track)) = with_devices("devices_are_listed_and_inserted_where_the_call_says")
    else {
        return;
    };
    let (all, size) = a.types(json!({"tool":"list_device_types"}));
    assert_eq!(all.len(), 50);
    assert!(all.iter().all(|t| t.parameters.is_none()));
    assert!(size < 10_000, "the whole list is {size} bytes");
    let (named, _) = a.types(json!({"tool":"list_device_types","device_type_ids":["eq","gain"]}));
    let [eq, gain] = &named[..] else {
        panic!("{named:?}");
    };
    assert_eq!(
        (eq.device_type_id.as_str(), gain.name.as_str()),
        ("eq", "Gain")
    );
    let find = |t: &DeviceType, id: &str| {
        let parameters = t.parameters.as_ref().unwrap();
        parameters.iter().find(|p| p.id == id).unwrap().clone()
    };
    let shape = find(eq, "b11type");
    let names: Vec<_> = shape
        .display
        .choices
        .iter()
        .map(|c| (c.value, c.name.as_str()))
        .collect();
    assert!(shape.display.stepped);
    assert_eq!(names[..2], [(0.0, "Low Shelf"), (1.0, "Peak")]);
    let units: Vec<_> = eq
        .parameters
        .iter()
        .flatten()
        .filter_map(|p| p.display.unit.as_deref())
        .collect();
    assert!(units.contains(&"Hz") && units.contains(&"dB"), "{units:?}");

    let first = a.insert(track, "gain");
    let described = a.describe(first);
    assert_eq!(
        described.parameters.len(),
        gain.parameters.as_ref().unwrap().len()
    );
    a.one_step(
        json!({"tool":"insert_device","track_id":track,"device_type_id":"compressor",
            "before_device_id":first,"params":{"threshold":-20.0},"bypassed":true}),
        |a, result| {
            let new = result.created_ids[0];
            assert_eq!(a.chain(track), [new, first]);
            assert_eq!(a.param(new, "threshold"), -20.0);
            assert!(
                a.f.app
                    .session
                    .project
                    .graph()
                    .get_box(new)
                    .unwrap()
                    .get(key::BYPASS)
                    .to_bool()
            );
        },
    );
    let last = a.insert(track, "gain");
    a.one_step(
        json!({"tool":"insert_device","track_id":track,"device_type_id":"compressor","after_device_id":first}),
        |a, result| assert_eq!(a.chain(track), [first, result.created_ids[0], last]),
    );
    let other = a.f.app.session.project.add_track("Other", Uuid::nil());
    for anchors in [
        json!({"tool":"insert_device","track_id":track,"device_type_id":"gain","after_device_id":first,"before_device_id":last}),
        json!({"tool":"insert_device","track_id":other,"device_type_id":"gain","after_device_id":first}),
    ] {
        assert!(matches!(a.refused(anchors), AgentError::InvalidEdit { .. }));
    }

    let squash = a.insert(track, "compressor");
    a.one_step(
        json!({"tool":"set_params","device_id":squash,"values":{"ratio":8.0,"knee":6.0}}),
        |a, _| {
            assert_eq!(
                (a.param(squash, "ratio"), a.param(squash, "knee")),
                (8.0, 6.0)
            )
        },
    );
    assert_eq!(
        a.refused(
            json!({"tool":"set_params","device_id":squash,"values":{"knee":3.0,"ratio":99.0}})
        ),
        AgentError::ParamOutOfRange {
            device_id: squash,
            param_id: "ratio".into()
        }
    );
}

#[test]
fn a_batch_is_one_step_all_or_none_and_asks_once() {
    let Some((mut a, track)) = with_devices("a_batch_is_one_step_all_or_none_and_asks_once") else {
        return;
    };
    let devices: Vec<_> = (0..12).map(|_| a.insert(track, "gain")).collect();
    let bus = a.f.app.session.project.add_track("Bus", Uuid::nil());
    let target = json!({"kind":"track","track_id":bus});

    // The send the batch adds is there for its next edit.
    let work = json!([
        {"tool":"rename_track","track_id":track,"name":"Lead"},
        {"tool":"set_params","device_id":devices[0],"values":{"gain":0.5}},
        {"tool":"add_send","track_id":track,"destination":target,"gain":0.5,"pan":0.0},
        {"tool":"set_send","track_id":track,"destination":target,"gain":0.25},
        {"tool":"insert_device","track_id":track,"device_type_id":"compressor","after_device_id":devices[0]},
    ]);
    let before = a.exact();
    let (undo, _) = a.steps();
    let result = batch(a.request(json!({"tool":"edit_batch","edits":work})));
    assert!(result.changed && result.results.iter().all(|r| r.changed));
    assert_eq!(a.steps(), (undo + 1, 0));
    assert_eq!(a.chain(track)[1], result.results[4].created_ids[0]);
    assert_eq!(a.f.app.session.project.sends(track)[0].gain, 0.25);
    a.f.command(commands::UNDO);
    assert_eq!(a.exact(), before);

    let mut bad = work.as_array().unwrap().clone();
    bad.push(json!({"tool":"remove_device","device_id":devices[1]}));
    bad.push(json!({"tool":"set_param","device_id":devices[1],"param_id":"gain","value":0.5}));
    let error = a.refused(json!({"tool":"edit_batch","edits":bad}));
    let AgentError::BatchEditRefused { failure } = error else {
        panic!("{error:?}");
    };
    assert_eq!(failure.index, 6);
    assert_eq!(
        failure.error,
        AgentError::UnknownDevice {
            device_id: devices[1]
        }
    );
    assert_eq!(a.steps().1, 1, "a refused batch keeps the redo step");

    let removals: Vec<_> = devices
        .iter()
        .map(|id| json!({"tool":"remove_device","device_id":id}))
        .collect();
    let request = json!({"tool":"edit_batch","edits":removals});
    let (question, reply) = a.asked(request.clone(), 0);
    assert_eq!(question.matches("remove “").count(), 10);
    assert!(question.ends_with("and 2 more"), "{question}");
    assert_eq!(
        reply,
        Reply::Error {
            error: Failure::ConfirmationDeclined
        }
    );
    let before = a.document();
    let (_, reply) = a.asked(request.clone(), 2);
    assert_eq!(batch(reply).results.len(), 12);
    assert!(a.chain(track).is_empty());
    a.f.command(commands::UNDO);
    assert_eq!(a.document(), before);

    // "Allow for this session" turned autonomous mode on. It covers a batch, and a replacement, as it does a single removal.
    assert!(batch(a.request(request)).changed);
    assert!(a.f.app.questions.is_empty());
    a.f.command(commands::UNDO);
    let reply = a.request(json!({"tool":"replace_device","device_id":devices[3],
        "devices":[{"device_type_id":"compressor"}]}));
    assert!(matches!(reply, Reply::Ok { .. }), "{reply:?}");
    assert!(a.f.app.questions.is_empty());
}

/// A response under Apple's extension: an AIFF, which the reader knows by its content.
#[test]
fn an_impulse_loaded_through_the_endpoint_is_saved_and_heard() {
    let Some((mut a, _)) =
        with_devices("an_impulse_loaded_through_the_endpoint_is_saved_and_heard")
    else {
        return;
    };
    let dir = scratch("agent-impulse");
    let track = import_dc(&mut a.f, &dir, 0.5, 2.0);
    let player = a.insert(track, "irplayer");
    let other = a.insert(track, "gain");
    let level = |a: &mut AgentFixture| {
        let blocks = (a.f.app.audio.rate() * 0.5) as usize / block(&a.f);
        a.f.backend.pump(&speakers(), 2);
        peak(&play_capture(&mut a.f, blocks, 0))
    };
    let dry = level(&mut a);
    assert!(
        (dry - 0.5).abs() < 1e-3,
        "a wire until a file is loaded: {dry}"
    );

    let file = dir.join("Spring.SDIR");
    std::fs::copy(
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join(
            "../../../devices/crates/zonus-devices/tests/data/irplayer/spring-stereo-96k.aiff",
        ),
        &file,
    )
    .unwrap();
    let load = json!({"tool":"load_device_file","device_id":player,"path":file});
    let state = |a: &AgentFixture| {
        let project = &a.f.app.session.project;
        let state = zonus_model::plugin::DeviceState::of(project.graph().get_box(player).unwrap());
        String::from_utf8_lossy(state.unwrap().data()).into_owned()
    };
    let (undo, _) = a.steps();
    assert!(a.edit(load).changed);
    assert_eq!(a.steps(), (undo + 1, 0));
    assert!(state(&a).contains("\"name\":\"Spring\""));
    let wet = level(&mut a);
    assert!((wet - dry).abs() > 0.01, "the response is heard: {wet}");

    // The save writes what runs: the impulse, not what the device was made with first.
    a.f.app.session.project.snapshot_plugin_states();
    assert!(state(&a).contains("\"name\":\"Spring\""));
    a.f.command(commands::UNDO);
    assert!(!state(&a).contains("impulse"));
    assert!(
        (level(&mut a) - dry).abs() < 1e-3,
        "undo empties the device"
    );
    a.f.command(commands::REDO);
    assert!((level(&mut a) - wet).abs() < 1e-3, "redo loads it again");

    let text = dir.join("notes.wav");
    std::fs::write(&text, "not audio").unwrap();
    for (device, path) in [
        (player, text),
        (player, "Spring.SDIR".into()),
        (player, dir.join("absent.wav")),
        (other, file),
    ] {
        let error = a.refused(json!({"tool":"load_device_file","device_id":device,"path":path}));
        assert!(matches!(error, AgentError::InvalidEdit { .. }), "{error:?}");
    }
    std::fs::remove_dir_all(dir).unwrap();
}
