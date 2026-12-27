//! Requests over the real local transport, with the running app driven by a test Host.

use std::io::{BufRead, BufReader, Write};
use std::path::Path;
use std::sync::{Arc, mpsc};
use std::time::Duration;

use zonus_agent_protocol::{
    Call, DestructiveRequest, DestructiveResponse, DetectRequest, DetectResponse, ENDPOINT_DIR,
    EditRequest, EditResponse, Failure, PROTOCOL_VERSION, ReadRequest, ReadResponse, Reply,
    ReplyBody, Request, TOKEN_FILE,
};
use zonus_box::Uuid;

use super::{Fixture, ShellModel, TestHost, commands};

const WAIT: Duration = Duration::from_secs(5);

struct TestDirectory(std::path::PathBuf);

impl TestDirectory {
    fn new() -> Self {
        // Use a short path on Unix so the settings folder fits in a socket address.
        let base = if cfg!(unix) {
            "/tmp".into()
        } else {
            std::env::temp_dir()
        };
        let dir = base.join(format!("zonus-agent-{}", Uuid::new_v4().simple()));
        std::fs::create_dir(&dir).unwrap();
        Self(dir)
    }
}

impl Drop for TestDirectory {
    fn drop(&mut self) {
        std::fs::remove_dir_all(&self.0).unwrap();
    }
}

#[cfg(unix)]
fn connect(dir: &Path) -> std::io::Result<std::os::unix::net::UnixStream> {
    let stream =
        std::os::unix::net::UnixStream::connect(dir.join(zonus_agent_protocol::UNIX_SOCKET))?;
    stream.set_read_timeout(Some(WAIT))?;
    stream.set_write_timeout(Some(WAIT))?;
    Ok(stream)
}

#[cfg(windows)]
fn connect(dir: &Path) -> std::io::Result<std::fs::File> {
    use std::os::windows::fs::OpenOptionsExt;
    use windows_sys::Win32::Foundation::ERROR_PIPE_BUSY;
    use windows_sys::Win32::Storage::FileSystem::{SECURITY_IDENTIFICATION, SECURITY_SQOS_PRESENT};

    let address = std::fs::read_to_string(dir.join(zonus_agent_protocol::WINDOWS_ADDRESS_FILE))?;
    let deadline = std::time::Instant::now() + WAIT;
    loop {
        let connection = std::fs::OpenOptions::new()
            .read(true)
            .write(true)
            .custom_flags(SECURITY_SQOS_PRESENT | SECURITY_IDENTIFICATION)
            .open(address.trim());
        match connection {
            Err(e)
                if e.raw_os_error() == Some(ERROR_PIPE_BUSY as i32)
                    && std::time::Instant::now() < deadline =>
            {
                std::thread::sleep(Duration::from_millis(10));
            }
            result => return result,
        }
    }
}

fn send(dir: &Path, call: &Call) -> BufReader<impl std::io::Read + use<>> {
    send_line(dir, &serde_json::to_string(call).unwrap())
}

fn send_line(dir: &Path, line: &str) -> BufReader<impl std::io::Read + use<>> {
    let mut stream = connect(dir).unwrap();
    stream.write_all(line.as_bytes()).unwrap();
    stream.write_all(b"\n").unwrap();
    BufReader::new(stream)
}

fn receive(mut reply: impl BufRead) -> Reply {
    let mut line = String::new();
    reply.read_line(&mut line).unwrap();
    serde_json::from_str(&line).unwrap()
}

fn call(token: Option<&str>, request: Request) -> Call {
    Call {
        protocol_version: PROTOCOL_VERSION,
        token: token.map(str::to_owned),
        request,
    }
}

fn install_waker(f: &mut Fixture) -> mpsc::Receiver<()> {
    let (wake, woken) = mpsc::channel();
    f.app.agent_wake = Some(Arc::new(move || {
        let _ = wake.send(());
    }));
    woken
}

fn pump(f: &mut Fixture, woken: &mpsc::Receiver<()>) {
    woken.recv_timeout(WAIT).unwrap();
    let mut host = TestHost {
        h: &mut f.h,
        s: &mut f.s,
    };
    f.app.pump_agent(&mut host);
}

fn token(dir: &Path) -> String {
    std::fs::read_to_string(dir.join(TOKEN_FILE))
        .unwrap()
        .trim()
        .to_owned()
}

#[test]
fn agent_refuses_off_missing_token_wrong_token_and_wrong_version() {
    let settings = TestDirectory::new();
    let dir = settings.0.join(ENDPOINT_DIR);
    let mut f = Fixture::with_model(ShellModel::load(Some(&settings.0)));
    let woken = install_waker(&mut f);
    f.with(|app, host| app.start_saved_agent_endpoint(host));
    assert!(connect(&dir).is_err());
    assert!(!dir.exists());

    f.with(|app, host| app.set_agent_enabled(host, true))
        .unwrap();
    let secret = token(&dir);
    assert_eq!(secret.len(), 64);
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        assert_eq!(
            std::fs::metadata(dir.join(TOKEN_FILE))
                .unwrap()
                .permissions()
                .mode()
                & 0o777,
            0o600
        );
    }

    for supplied in [None, Some("wrong")] {
        let request = Request::Read(ReadRequest::ListTracks);
        assert_eq!(
            receive(send(&dir, &call(supplied, request))),
            Reply::Error {
                error: Failure::Unauthorized
            },
        );
    }
    let mut request = call(Some(&secret), Request::Read(ReadRequest::ListTracks));
    request.protocol_version += 1;
    assert_eq!(
        receive(send(&dir, &request)),
        Reply::Error {
            error: Failure::VersionMismatch {
                client_version: request.protocol_version,
                server_version: PROTOCOL_VERSION,
            }
        },
    );
    // A newer client's request this version does not know is still a version mismatch, not an
    // invalid request, so the bridge can name both versions.
    let newer = serde_json::json!({
        "protocol_version": PROTOCOL_VERSION + 1,
        "token": secret,
        "request": { "tool": "a_tool_from_the_future", "extra": 1 },
        "a_field_from_the_future": true,
    });
    assert_eq!(
        receive(send_line(&dir, &newer.to_string())),
        Reply::Error {
            error: Failure::VersionMismatch {
                client_version: PROTOCOL_VERSION + 1,
                server_version: PROTOCOL_VERSION,
            }
        },
    );
    let unknown = serde_json::json!({
        "protocol_version": PROTOCOL_VERSION,
        "token": secret,
        "request": { "tool": "a_tool_from_the_future" },
    });
    assert_eq!(
        receive(send_line(&dir, &unknown.to_string())),
        Reply::Error {
            error: Failure::InvalidRequest
        },
    );
    assert!(woken.try_recv().is_err());

    let mut second = Fixture::with_model(ShellModel::load(Some(&settings.0)));
    install_waker(&mut second);
    assert!(
        second
            .with(|app, host| app.set_agent_enabled(host, true))
            .is_err()
    );
    assert!(
        token(&dir) == secret,
        "a second app replaced the active token"
    );

    f.with(|app, host| app.set_agent_enabled(host, false))
        .unwrap();
    assert!(connect(&dir).is_err());
    assert!(!dir.join(TOKEN_FILE).exists());
    assert!(!super::audio_settings(Some(&settings.0)).agent_endpoint_enabled);

    f.with(|app, host| app.set_agent_enabled(host, true))
        .unwrap();
    assert!(token(&dir) != secret, "each enable must issue a new token");
    assert_eq!(
        receive(send(
            &dir,
            &call(Some(&secret), Request::Read(ReadRequest::ListTracks))
        )),
        Reply::Error {
            error: Failure::Unauthorized
        },
    );
}

#[test]
fn agent_reads_and_edits_only_when_the_host_pumps_the_queue() {
    let settings = TestDirectory::new();
    let dir = settings.0.join(ENDPOINT_DIR);
    let mut f = Fixture::with_model(ShellModel::load(Some(&settings.0)));
    let woken = install_waker(&mut f);
    f.command(commands::ADD_TRACK);
    let track_id = f.app.view.selected_track().unwrap();

    let mut saved = super::audio_settings(Some(&settings.0));
    saved.agent_endpoint_enabled = true;
    saved.save_to(&settings.0.join("settings.json")).unwrap();
    f.app.audio_settings = super::audio_settings(Some(&settings.0));
    f.with(|app, host| app.start_saved_agent_endpoint(host));
    let secret = token(&dir);

    let read = send(
        &dir,
        &call(Some(&secret), Request::Read(ReadRequest::ListTracks)),
    );
    pump(&mut f, &woken);
    let Reply::Ok {
        result: ReplyBody::Read(response),
    } = receive(read)
    else {
        panic!("the endpoint must return a track list");
    };
    let ReadResponse::ListTracks { tracks } = *response else {
        panic!("the endpoint must return a track list");
    };
    assert!(
        tracks
            .iter()
            .any(|track| track.track_id == track_id && track.name == "Track 1")
    );

    let before = f.app.session.project.graph().history_steps();
    let rename = EditRequest::RenameTrack {
        track_id,
        name: "Agent rename".into(),
    };
    let reply = send(&dir, &call(Some(&secret), Request::Edit(rename)));
    assert_eq!(f.app.session.project.track_name(track_id), "Track 1");
    pump(&mut f, &woken);
    assert_eq!(
        receive(reply),
        Reply::Ok {
            result: ReplyBody::Edit(EditResponse::RenameTrack {
                track_id,
                name: "Agent rename".into(),
                changed: true,
            })
        },
    );
    assert_eq!(
        f.app.session.project.graph().history_steps(),
        (before.0 + 1, 0)
    );
    f.command(commands::UNDO);
    assert_eq!(f.app.session.project.track_name(track_id), "Track 1");

    drop(f);
    assert!(!dir.join(TOKEN_FILE).exists());
    assert!(connect(&dir).is_err());
    assert!(super::audio_settings(Some(&settings.0)).agent_endpoint_enabled);
}

#[test]
fn agent_delete_needs_confirmation_and_is_scoped_to_the_requested_track() {
    let settings = TestDirectory::new();
    let dir = settings.0.join(ENDPOINT_DIR);
    let mut f = Fixture::with_model(ShellModel::load(Some(&settings.0)));
    let woken = install_waker(&mut f);
    f.command(commands::ADD_TRACK);
    let track_id = f.app.view.selected_track().unwrap();
    f.command(commands::ADD_TRACK);
    let other = f.app.view.selected_track().unwrap();
    f.app.view.toggle_track_selection(track_id);
    f.with(|app, host| app.set_agent_enabled(host, true))
        .unwrap();
    let secret = token(&dir);
    let request = call(
        Some(&secret),
        Request::Destructive(DestructiveRequest::DeleteTrack { track_id }),
    );
    let before = f.app.session.project.graph().history_steps();

    let reply = send(&dir, &request);
    pump(&mut f, &woken);
    assert!(f.app.session.project.track_box(track_id).is_some());
    assert_eq!(f.s.alerts.last().unwrap().title, "Delete Track?");
    let read = call(Some(&secret), Request::Read(ReadRequest::ListTracks));
    assert_eq!(
        receive(send(&dir, &read)),
        Reply::Error {
            error: Failure::Busy
        }
    );

    f.s.answers.push_back(Some(0));
    f.answer_questions();
    assert_eq!(
        receive(reply),
        Reply::Error {
            error: Failure::ConfirmationDeclined
        }
    );
    assert_eq!(f.app.session.project.graph().history_steps(), before);

    let reply = send(&dir, &request);
    pump(&mut f, &woken);
    f.app
        .session
        .project
        .set_track_name(track_id, "Changed while waiting");
    f.s.answers.push_back(Some(1));
    f.answer_questions();
    assert_eq!(
        receive(reply),
        Reply::Error {
            error: Failure::ProjectChanged
        }
    );
    assert!(f.app.session.project.track_box(track_id).is_some());

    let reply = send(&dir, &request);
    pump(&mut f, &woken);
    let (undo, _) = f.app.session.project.graph().history_steps();
    f.s.answers.push_back(Some(1));
    f.answer_questions();
    assert_eq!(
        receive(reply),
        Reply::Ok {
            result: ReplyBody::Destructive(DestructiveResponse::DeleteTrack { track_id }),
        }
    );
    let project = &f.app.session.project;
    assert!(project.track_box(track_id).is_none());
    assert!(project.track_box(other).is_some());
    assert_eq!(project.graph().history_steps(), (undo + 1, 0));
    f.command(commands::UNDO);
    assert!(f.app.session.project.track_box(track_id).is_some());
}

#[test]
fn autonomous_agent_session_restores_the_project_and_resets_with_the_endpoint() {
    use zonus_app_core::general_settings::RowValue;
    use zonus_app_ui::settings_rows_view::RowAction;

    let settings = TestDirectory::new();
    let dir = settings.0.join(ENDPOINT_DIR);
    let mut f = Fixture::with_model(ShellModel::load(Some(&settings.0)));
    let woken = install_waker(&mut f);
    f.command(commands::ADD_TRACK);
    let first = f.app.view.selected_track().unwrap();
    f.command(commands::ADD_TRACK);
    let second = f.app.view.selected_track().unwrap();
    f.with(|app, host| app.set_agent_enabled(host, true))
        .unwrap();
    let secret = token(&dir);
    let delete = |track_id| {
        call(
            Some(&secret),
            Request::Destructive(DestructiveRequest::DeleteTrack { track_id }),
        )
    };
    let win = f.app.main_window().unwrap();
    let before = f.app.session.project.graph().write_to_string();
    let steps = f.app.session.project.graph().history_steps();
    let pending = send(&dir, &delete(first));
    pump(&mut f, &woken);
    assert_eq!(
        f.s.alerts.last().unwrap().buttons,
        ["Cancel", "Delete Track", "Allow for this session"]
    );
    assert!(f.app.agent_session.is_none());
    f.s.answers.push_back(Some(2));
    f.answer_questions();
    assert!(matches!(receive(pending), Reply::Ok { .. }));
    assert!(f.app.title_shown.contains("Autonomous agent mode"));

    let pending = send(&dir, &delete(second));
    pump(&mut f, &woken);
    assert!(f.app.questions.is_empty());
    assert!(matches!(receive(pending), Reply::Ok { .. }));
    assert!(f.app.session.project.track_box(second).is_none());
    f.command(commands::UNDO);
    f.command(commands::REDO);
    f.s.answers.push_back(Some(1));
    f.with(|app, host| app.agent_settings_action(host, win, RowAction(2, RowValue::Pressed)));
    assert_eq!(f.app.session.project.graph().write_to_string(), before);
    assert_eq!(f.app.session.project.graph().history_steps(), (steps.0, 2));
    f.with(|app, host| app.set_agent_enabled(host, false))
        .unwrap();
    assert!(!f.app.title_shown.contains("Autonomous agent mode"));
    f.with(|app, host| app.set_agent_enabled(host, true))
        .unwrap();
    let request = call(Some(&token(&dir)), delete(second).request);
    let pending = send(&dir, &request);
    pump(&mut f, &woken);
    assert_eq!(f.app.questions.len(), 1);
    f.answer_questions();
    assert_eq!(
        receive(pending),
        Reply::Error {
            error: Failure::ConfirmationDeclined
        }
    );
}

#[test]
fn agent_cannot_enable_autonomous_mode_and_saving_still_requires_approval() {
    use serde_json::json;
    use zonus_app_core::general_settings::RowValue;
    use zonus_app_ui::settings_rows_view::RowAction;

    let settings = TestDirectory::new();
    let dir = settings.0.join(ENDPOINT_DIR);
    let mut f = Fixture::with_model(ShellModel::load(Some(&settings.0)));
    let woken = install_waker(&mut f);
    f.command(commands::ADD_TRACK);
    f.with(|app, host| app.set_agent_enabled(host, true))
        .unwrap();
    let secret = token(&dir);
    for request in [
        json!({"tool":"set_autonomous_mode","enabled":true}),
        json!({"tool":"run_command","id":commands::ADD_TRACK.0,"autonomous":true}),
    ] {
        let invalid =
            json!({"protocol_version": PROTOCOL_VERSION, "token": secret, "request": request});
        assert_eq!(
            receive(send_line(&dir, &invalid.to_string())),
            Reply::Error {
                error: Failure::InvalidRequest
            }
        );
        assert!(f.app.agent_session.is_none());
    }

    let win = f.app.main_window().unwrap();
    let turn_on = |app: &mut super::super::ZonusApp, host: &mut TestHost<'_>| {
        app.agent_settings_action(host, win, RowAction(1, RowValue::Choice(1)));
    };
    f.app.session.project.graph_mut().begin_transaction();
    f.with(turn_on);
    assert!(f.app.agent_session.is_none());
    f.app.session.project.graph_mut().commit_transaction();
    f.with(turn_on);
    assert!(f.app.agent_session.is_some());
    let save = call(
        Some(&secret),
        Request::AppEdit(zonus_agent_protocol::AppEdit::RunCommand {
            id: commands::SAVE_PROJECT.0,
        }),
    );
    let pending = send(&dir, &save);
    pump(&mut f, &woken);
    assert_eq!(f.app.questions.len(), 1);
    assert_eq!(f.s.alerts.last().unwrap().buttons, ["Cancel", "Allow Once"]);
    f.answer_questions();
    assert_eq!(
        receive(pending),
        Reply::Error {
            error: Failure::ConfirmationDeclined
        }
    );

    let command = call(
        Some(&secret),
        Request::AppEdit(zonus_agent_protocol::AppEdit::RunCommand {
            id: commands::DELETE_TRACK.0,
        }),
    );
    let pending = send(&dir, &command);
    pump(&mut f, &woken);
    assert!(f.app.questions.is_empty());
    assert!(matches!(receive(pending), Reply::Ok { .. }));
}

#[test]
fn agent_disable_cancels_a_pending_confirmation() {
    let settings = TestDirectory::new();
    let dir = settings.0.join(ENDPOINT_DIR);
    let mut f = Fixture::with_model(ShellModel::load(Some(&settings.0)));
    let woken = install_waker(&mut f);
    f.command(commands::ADD_TRACK);
    let track_id = f.app.view.selected_track().unwrap();
    f.with(|app, host| app.set_agent_enabled(host, true))
        .unwrap();

    let request = call(
        Some(&token(&dir)),
        Request::Destructive(DestructiveRequest::DeleteTrack { track_id }),
    );
    let _waiting = send(&dir, &request);
    pump(&mut f, &woken);
    assert_eq!(f.app.questions.len(), 1);
    f.with(|app, host| app.set_agent_enabled(host, false))
        .unwrap();
    assert!(f.app.questions.is_empty());
    assert!(f.app.session.project.track_box(track_id).is_some());
}

#[test]
fn agent_listener_failure_withdraws_discovery_and_turns_off_the_setting() {
    use zonus_app_core::general_settings::Row;

    let settings = TestDirectory::new();
    let dir = settings.0.join(ENDPOINT_DIR);
    let mut f = Fixture::with_model(ShellModel::load(Some(&settings.0)));
    let woken = install_waker(&mut f);
    f.with(|app, host| app.set_agent_enabled(host, true))
        .unwrap();
    f.app.agent_endpoint.as_ref().unwrap().fail_listener();
    pump(&mut f, &woken);

    assert!(!dir.join(TOKEN_FILE).exists());
    assert!(connect(&dir).is_err());
    assert!(matches!(
        f.app.agent_settings_rows()[0],
        Row::Choice { selected: 0, .. }
    ));
    assert!(!super::audio_settings(Some(&settings.0)).agent_endpoint_enabled);
    assert!(f.status().contains("test listener failure"));

    f.with(|app, host| app.set_agent_enabled(host, true))
        .unwrap();
    assert!(connect(&dir).is_ok());
}

#[test]
fn agent_detects_tempo_bars_and_beats_by_id_and_refuses_a_stale_result() {
    let settings = TestDirectory::new();
    let dir = settings.0.join(ENDPOINT_DIR);
    let mut f = Fixture::with_model(ShellModel::load(Some(&settings.0)));
    let woken = install_waker(&mut f);
    f.with(|app, host| app.set_agent_enabled(host, true))
        .unwrap();
    let token = token(&dir);
    let wav = settings.0.join("clicks.wav");
    super::tempo_detect::clicks(&wav, f.app.audio.rate() as u32, 100.0, 30.0);
    f.s.files.push_back(vec![wav]);
    f.command(commands::IMPORT_AUDIO);
    super::import::finish_import(&mut f);
    let project = &mut f.app.session.project;
    let clip_id = project
        .tracks()
        .iter()
        .flat_map(|t| project.clip_ids(*t))
        .next()
        .unwrap();
    // Set a suitable initial tempo for the two hint-based detectors.
    project.set_tempo(100.0);
    f.app.view.clear_all_selection();
    let snapshot = |f: &Fixture| {
        let project = &f.app.session.project;
        (
            project.tempo_map(),
            project.meter_map(),
            project.clip_native_tempo(clip_id),
            project.graph().history_steps().0,
        )
    };
    let before = snapshot(&f);
    let alerts = f.s.alerts.len();
    for (request, prefix) in [
        (DetectRequest::DetectTempo { clip_id }, "Detected a steady"),
        (DetectRequest::DetectBars { clip_id }, "Detected "),
        (DetectRequest::DetectBeatGrid { clip_id }, "Tracked "),
    ] {
        let reply = send(&dir, &call(Some(&token), Request::Detect(request)));
        pump(&mut f, &woken);
        assert!(f.app.settings_ui.detect.is_some());
        super::tempo_detect::finish_detection(&mut f);
        let Reply::Ok {
            result:
                ReplyBody::Detect(DetectResponse {
                    request: echoed,
                    changed,
                    notice,
                }),
        } = receive(reply)
        else {
            panic!("expected detection result for {request:?}");
        };
        assert_eq!(echoed, request);
        assert!(changed && notice.starts_with(prefix), "{notice}");
        assert_eq!(snapshot(&f).3, before.3 + 1);
        assert_eq!(f.s.alerts.len(), alerts);
        f.command(commands::UNDO);
        assert_eq!(snapshot(&f), before);
    }

    let reply = send(
        &dir,
        &call(
            Some(&token),
            Request::Detect(DetectRequest::DetectTempo { clip_id }),
        ),
    );
    pump(&mut f, &woken);
    f.app.session.project.set_tempo(105.0);
    let edited = snapshot(&f);
    super::tempo_detect::finish_detection(&mut f);
    assert_eq!(
        receive(reply),
        Reply::Error {
            error: Failure::ProjectChanged
        }
    );
    assert_eq!(snapshot(&f), edited);
}

#[test]
fn agent_mcp_client_lists_tools_and_reads_tracks_through_the_bridge() {
    use serde_json::{Value, json};
    use std::process::{Command, Stdio};

    // Build the separate binary without a Rust dependency from the app to the bridge. Cargo's
    // artifact message provides its path for custom target directories as well as the default.
    let build = Command::new(env!("CARGO"))
        .args([
            "build",
            "--locked",
            "-p",
            "zonus-mcp",
            "--message-format=json",
        ])
        .current_dir(concat!(env!("CARGO_MANIFEST_DIR"), "/../.."))
        .output()
        .unwrap();
    assert!(
        build.status.success(),
        "{}",
        String::from_utf8_lossy(&build.stderr)
    );
    let executable = String::from_utf8_lossy(&build.stdout)
        .lines()
        .filter_map(|line| serde_json::from_str::<Value>(line).ok())
        .find_map(|message| message["executable"].as_str().map(str::to_owned))
        .expect("Cargo produced the MCP binary");

    let settings = TestDirectory::new();
    let mut f = Fixture::with_model(ShellModel::load(Some(&settings.0)));
    let woken = install_waker(&mut f);
    f.command(commands::ADD_TRACK);
    let track = f.app.view.selected_track().unwrap();
    f.with(|app, host| app.set_agent_enabled(host, true))
        .unwrap();

    struct Bridge(std::process::Child);
    impl Drop for Bridge {
        fn drop(&mut self) {
            let _ = self.0.kill();
            let _ = self.0.wait();
        }
    }

    let mut bridge = Bridge(
        Command::new(executable)
            .env("ZONUS_SETTINGS_DIR", &settings.0)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap(),
    );
    let mut input = bridge.0.stdin.take().unwrap();
    let output = bridge.0.stdout.take().unwrap();
    let (replies, reply) = mpsc::channel();
    std::thread::spawn(move || {
        for line in BufReader::new(output).lines() {
            if replies.send(line).is_err() {
                break;
            }
        }
    });
    let mut send = |value: Value| {
        writeln!(input, "{value}").unwrap();
        input.flush().unwrap();
    };
    let receive = |id| {
        let line = reply.recv_timeout(WAIT).unwrap().unwrap();
        let reply: Value = serde_json::from_str(&line).unwrap();
        assert_eq!(reply["id"], id);
        assert!(reply.get("result").is_some(), "{reply}");
        reply["result"].clone()
    };

    send(json!({
        "jsonrpc": "2.0", "id": 1, "method": "initialize",
        "params": {"protocolVersion": "2025-11-25", "capabilities": {},
                   "clientInfo": {"name": "zonus-test", "version": "1"}}
    }));
    assert_eq!(receive(1)["serverInfo"]["name"], "zonus-mcp");
    // The handshake's probe wakes the app for the status bar's agent indicator.
    woken.recv_timeout(WAIT).unwrap();
    send(json!({"jsonrpc": "2.0", "method": "notifications/initialized"}));
    send(json!({"jsonrpc": "2.0", "id": 2, "method": "tools/list"}));
    let tools = receive(2)["tools"].as_array().unwrap().clone();
    assert_eq!(
        tools
            .iter()
            .map(|tool| tool["name"].as_str().unwrap())
            .collect::<Vec<_>>(),
        [
            "list_tracks",
            "describe_project",
            "describe_track",
            "describe_device",
            "check_mix",
            "find",
            "list_commands",
            "history_summary",
            "list_regions",
            "list_device_types",
            "rename_track",
            "add_track",
            "set_track_colour",
            "move_track",
            "group_tracks",
            "set_track_volume",
            "set_track_pan",
            "set_track_mute",
            "set_track_solo",
            "add_send",
            "set_send",
            "remove_send",
            "remove_device",
            "move_device",
            "set_device_bypass",
            "add_midi_clip",
            "set_midi_notes",
            "reverse_clip",
            "quantize_clip",
            "remove_clip_fades",
            "set_clip_fades",
            "split_clip",
            "move_clip",
            "insert_device",
            "replace_device",
            "set_param",
            "set_params",
            "load_device_file",
            "edit_batch",
            "add_track_from_template",
            "save_preset",
            "load_preset",
            "normalize_clip",
            "run_command",
            "create_macro",
            "align_bars",
            "set_tempo_point",
            "remove_tempo_point",
            "set_meter",
            "scale_tempo",
            "ritardando",
            "follow_tempo",
            "detect_tempo",
            "detect_bars",
            "detect_beat_grid",
            "delete_track",
            "add_marker",
            "add_region",
            "render_audio",
            "measure",
            "match_loudness",
            "import_audio",
            "new_project",
            "save_project"
        ]
    );
    let rename = &tools
        .iter()
        .find(|tool| tool["name"] == "rename_track")
        .unwrap()["inputSchema"];
    assert_eq!(rename["properties"]["track_id"]["format"], "uuid");
    assert_eq!(rename["required"], json!(["track_id", "name"]));
    assert_eq!(rename["additionalProperties"], false);
    assert!(rename["properties"].get("tool").is_none());

    send(json!({"jsonrpc": "2.0", "id": 3, "method": "tools/call",
                "params": {"name": "list_tracks", "arguments": {}}}));
    pump(&mut f, &woken);
    let result = receive(3);
    assert!(
        result["structuredContent"]["tracks"]
            .as_array()
            .unwrap()
            .iter()
            .any(|entry| entry == &json!({"track_id": track, "name": "Track 1"}))
    );
    send(json!({"jsonrpc": "2.0", "id": 4, "method": "tools/call",
                "params": {"name": "describe_track", "arguments": {"track_id":track}}}));
    pump(&mut f, &woken);
    assert_eq!(receive(4)["structuredContent"]["track"]["name"], "Track 1");

    send(json!({"jsonrpc": "2.0", "id": 5, "method": "tools/call",
                "params": {"name": "list_commands", "arguments": {}}}));
    pump(&mut f, &woken);
    let result = receive(5);
    assert!(
        result["structuredContent"]["commands"]
            .as_array()
            .unwrap()
            .iter()
            .any(|command| command["id"] == json!(commands::UNDO.0) && command["enabled"] == true)
    );

    let ritardando = &tools
        .iter()
        .find(|tool| tool["name"] == "ritardando")
        .unwrap()["inputSchema"];
    assert_eq!(ritardando["required"], json!(["range", "to_bpm"]));
    assert_eq!(
        ritardando["properties"]["range"]["anyOf"][0]["required"],
        json!(["start", "end"])
    );
    assert_eq!(
        ritardando["properties"]["range"]["anyOf"][1]["required"],
        json!(["region"])
    );
    send(json!({"jsonrpc": "2.0", "id": 6, "method": "tools/call",
    "params": {"name": "ritardando", "arguments": {
        "range": {"start": 2.0, "end": 6.0}, "to_bpm": 80.0
    }}}));
    let before = f.app.session.project.tempo_map();
    pump(&mut f, &woken);
    assert_eq!(
        receive(6)["structuredContent"],
        json!({"tool":"ritardando", "changed":true})
    );
    assert_eq!(f.app.session.project.tempo_map().tempo_at(6.0), 80.0);
    f.command(commands::UNDO);
    assert_eq!(f.app.session.project.tempo_map(), before);

    send(json!({"jsonrpc": "2.0", "id": 7, "method": "tools/call",
                "params": {"name": "set_track_pan", "arguments": {"track_id": track, "pan": -0.5}}}));
    pump(&mut f, &woken);
    assert_eq!(receive(7)["structuredContent"], json!({"changed": true}));
    assert_eq!(f.app.session.project.track_pan(track), -0.5);
    f.command(commands::UNDO);
    assert_eq!(f.app.session.project.track_pan(track), 0.0);

    let before = f.app.session.project.graph().write_to_string();
    send(json!({"jsonrpc": "2.0", "id": 8, "method": "tools/call",
    "params": {"name": "add_marker", "arguments": {
        "name": "Outro", "position": 0.5
    }}}));
    pump(&mut f, &woken);
    assert_eq!(
        receive(8)["structuredContent"],
        json!({"tool": "add_marker", "marker": {
            "name": "Outro", "start_seconds": 0.5, "length_seconds": 0.0, "colour_argb": 0
        }})
    );

    let region = json!({
        "name": "Outro", "start_seconds": 1.0, "length_seconds": 2.0, "colour_argb": 0
    });
    send(json!({"jsonrpc": "2.0", "id": 9, "method": "tools/call",
    "params": {"name": "add_region", "arguments": {
        "name": "Outro", "start": 1.0, "end": 3.0
    }}}));
    pump(&mut f, &woken);
    assert_eq!(
        receive(9)["structuredContent"],
        json!({"tool": "add_region", "region": region})
    );

    send(json!({"jsonrpc": "2.0", "id": 10, "method": "tools/call",
                "params": {"name": "list_regions", "arguments": {}}}));
    pump(&mut f, &woken);
    assert_eq!(
        receive(10)["structuredContent"],
        json!({"tool": "list_regions", "regions": [region]})
    );

    send(json!({"jsonrpc": "2.0", "id": 11, "method": "tools/call",
    "params": {"name": "scale_tempo", "arguments": {
        "range": {"region": "Outro"}, "factor": 0.75
    }}}));
    pump(&mut f, &woken);
    assert_eq!(
        receive(11)["structuredContent"],
        json!({"tool": "scale_tempo", "changed": true})
    );
    f.command(commands::UNDO);
    assert_eq!(f.app.session.project.markers().len(), 2);

    // The local client must wait for the person to choose a file in Zonus.
    send(json!({"jsonrpc": "2.0", "id": 12, "method": "tools/call",
    "params": {"name": "render_audio", "arguments": {
        "range": {"region": "Outro"}, "target": {"kind": "tracks", "track_ids": [track]}
    }}}));
    pump(&mut f, &woken);
    assert_eq!(
        receive(12)["structuredContent"]["error"]["code"],
        "confirmation_declined"
    );

    let path = settings.0.join("Outro.wav");
    f.s.saves.push_back(path.clone());
    send(json!({"jsonrpc": "2.0", "id": 13, "method": "tools/call",
    "params": {"name": "render_audio", "arguments": {
        "range": {"region": "Outro"}, "target": {"kind": "tracks", "track_ids": [track]}
    }}}));
    pump(&mut f, &woken);
    while f.app.exporting() {
        f.with(|app, host| app.poll_lane_g(host, std::time::Instant::now()));
    }
    assert_eq!(
        receive(13)["structuredContent"],
        json!({"tool": "render_audio", "files": [path]})
    );
    let wave = zonus_wav::read_file(&path).unwrap();
    assert_eq!(
        wave.channels[0].len(),
        2 * wave.info.spec.sample_rate as usize
    );

    send(json!({"jsonrpc": "2.0", "id": 14, "method": "tools/call",
    "params": {"name": "measure", "arguments": {
        "range": {"region": "Outro"}, "track_id": track
    }}}));
    pump(&mut f, &woken);
    while f
        .with(|app, host| app.poll_agent_analysis(host, std::time::Instant::now()))
        .is_some()
    {}
    let result = receive(14)["structuredContent"].clone();
    assert_eq!(result["tool"], "measure");
    assert_eq!(result["track_id"], json!(track));
    assert_eq!(result["start_seconds"], 1.0);
    assert_eq!(result["end_seconds"], 3.0);
    assert_eq!(result["report"]["frames"], json!(wave.channels[0].len()));
    assert_eq!(result["report"]["sample_peak_dbfs"], Value::Null);

    send(json!({"jsonrpc": "2.0", "id": 15, "method": "tools/call",
    "params": {"name": "match_loudness", "arguments": {
        "target_lufs": -14.0, "max_true_peak": -1.0, "range": {"region": "Outro"}
    }}}));
    pump(&mut f, &woken);
    while f
        .with(|app, host| app.poll_agent_analysis(host, std::time::Instant::now()))
        .is_some()
    {}
    let result = receive(15)["structuredContent"].clone();
    assert_eq!(result["tool"], "match_loudness");
    assert_eq!(result["stop"], "no_measurable_loudness");
    assert_eq!(result["changed"], false);

    f.command(commands::UNDO);
    assert_eq!(f.app.session.project.markers().len(), 1);
    f.command(commands::UNDO);
    assert_eq!(f.app.session.project.graph().write_to_string(), before);
}

#[path = "gui_tests_agent_edit.rs"]
mod editing;

#[path = "gui_tests_agent_match.rs"]
mod matching;

#[path = "gui_tests_agent_status.rs"]
mod status;
