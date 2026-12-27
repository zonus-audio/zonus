"""The settings windows: Settings (theme, UI scale, shortcuts, macros, menus, toolbars, MIDI Control),
Audio Settings and Measure Latency, Project Settings, and File > Open Recent.

Each of these is an OS window of its own: the probe's `windows` and the AX tree list it by title. A
setting is checked where it lives -- `ui.json`, `keymap.json` or `settings.json` in the test's own
settings folder, or the graph for a project setting -- and the ones a person expects to keep are
checked again in a second app started on the same settings folder.
"""

import json
import math
import os
import select
import shutil
import socket
import struct
import subprocess
import tempfile
import wave

from harness import App, Failure, Skip, centre, test, until

SETTINGS = "Settings"
AUDIO = "Audio Settings"
LATENCY = "Measure Latency"
PROJECT = "Project Settings"

# Command ids (zonus-app-core command_ids.rs), as keymap.json, macros and menus store them.
UNDO, REDO, ADD_TRACK = 8199, 8200, 8209

# zonus_agent_protocol::PROTOCOL_VERSION: the app answers any other with version_mismatch.
AGENT_PROTOCOL_VERSION = 10


# --- files in the settings folder -------------------------------------------------------------

def read_json(path):
    try:
        with open(path, encoding="utf-8") as f:
            return json.load(f)
    except (OSError, ValueError):
        return None


def ui_json(app):
    return read_json(os.path.join(app.settings_dir, "ui.json")) or {}


def keymap_json(app):
    return read_json(os.path.join(app.settings_dir, "keymap.json")) or {}


def settings_json(app):
    return read_json(os.path.join(app.settings_dir, "settings.json")) or {}


def holds_id(value, wanted):
    """Whether a command item with id wanted is anywhere in value (a menu section, a toolbar)."""
    if isinstance(value, dict):
        return value.get("id") == wanted or any(holds_id(v, wanted) for v in value.values())
    if isinstance(value, list):
        return any(holds_id(v, wanted) for v in value)
    return False


def restart(app, project=None, keep_unsaved=False):
    """The app quit and a second one started on the same work and settings folders. The caller
    closes the one returned. The quit is a signal, which the app takes for a crash: what it kept of
    an unsaved project goes, or the second app would open with a question, unless keep_unsaved."""
    app.close()
    if not keep_unsaved:
        shutil.rmtree(os.path.join(app.settings_dir, "Recovery"), ignore_errors=True)
    return App(app.binary, app.workdir, project=project)


# --- the AX tree, window by window --------------------------------------------------------------

def windows(tree):
    """(window element, the elements inside it) for each of the app's windows, in AX order."""
    out = []
    for e in tree:
        if e["d"] == 0:
            out.append((e, []))
        elif out:
            out[-1][1].append(e)
    return out


def window_elements(app, title, tree=None):
    for w, inside in windows(tree or app.ax()):
        if w["role"] == "AXWindow" and w["name"] == title:
            return inside
    return []


def find_in(app, title, role, name=None, value=None, shown=True, tree=None):
    """The first element of role (named name, value starting with value) in the window titled title;
    with shown, only one that takes room on the screen."""
    for e in window_elements(app, title, tree):
        if e["role"] != role or (name is not None and e["name"] != name):
            continue
        if value is not None and not (e["value"] or "").startswith(value):
            continue
        if shown and not (e["frame"] and e["frame"][2] > 0 and e["frame"][3] > 0):
            continue
        return e
    return None


def wait_in(app, title, role, name=None, value=None, timeout=6.0):
    e = until(lambda: find_in(app, title, role, name, value), timeout, 0.2)
    if not e:
        seen = sorted({f"{x['role']}:{x['name'] or x['value']}" for x in window_elements(app, title)})
        raise Failure(f"no {role} {name or ''} {value or ''} in {title!r} within {timeout} s; it has {seen[:60]}")
    return e


def click_in(app, title, role, name=None, value=None):
    e = wait_in(app, title, role, name, value)
    app.click(*centre(e["frame"]))
    return e


def count_windows(app, title):
    return sum(1 for w, _ in windows(app.ax()) if w["role"] == "AXWindow" and w["name"] == title)


def open_window(app, title, *menu_path):
    """A window opened from the menu bar, waited for by its title."""
    app.menu(*menu_path)
    app.wait(lambda: count_windows(app, title) == 1, f"the {title} window opened")


def close_window_where(app, is_it, what):
    """The close button in the title bar of the first window is_it(window, elements) accepts."""
    for w, inside in windows(app.ax()):
        if w["role"] == "AXWindow" and is_it(w, inside):
            close = next((e for e in inside if e["role"] == "AXButton" and e.get("sub") == "AXCloseButton"), None)
            if not close:
                raise Failure(f"{what} has no close button")
            app.click(*centre(close["frame"]))
            return
    raise Failure(f"no window {what}")


def close_window(app, title):
    close_window_where(app, lambda w, _: w["name"] == title, title)
    app.wait(lambda: count_windows(app, title) == 0, f"the {title} window closed")


def open_tab(app, title, tab):
    """Tab shown in a window's tab strip: clicked there, or chosen from the "More tabs" menu when it
    waits behind it (a tab that does not fit the strip is not in the AX tree at all)."""
    wait_in(app, title, "AXTabGroup")
    e = until(lambda: find_in(app, title, "AXRadioButton", tab, shown=False), 2, 0.2)
    if e and e["frame"] and e["frame"][2] > 0:
        app.click(*centre(e["frame"]))
    else:
        item = None
        for _ in range(2):
            click_in(app, title, "AXButton", "More tabs")
            item = until(lambda: app.find_menu_item(tab), 3, 0.15)
            if item:
                break
        if not item:
            raise Failure(f"no tab {tab!r} in {title!r}, nor behind More tabs: {app.menu_items()}")
        app.click(*centre(item["frame"]))
    app.wait(lambda: (lambda t: t and t["frame"][2] > 0 and t["value"] in ("1", "true"))(
        find_in(app, title, "AXRadioButton", tab, shown=False)), f"the {tab} tab chosen")


def all_tabs(app, title):
    """The names of a window's tabs: those on its strip and those behind More tabs."""
    tabs = [e["name"] for e in window_elements(app, title) if e["role"] == "AXRadioButton"]
    if find_in(app, title, "AXButton", "More tabs"):
        # A window not in front takes the first click to come forward.
        more = []
        for _ in range(2):
            click_in(app, title, "AXButton", "More tabs")
            more = until(lambda: app.menu_items(), 3, 0.15)
            if more:
                break
        if not more:
            raise Failure(f"More tabs in {title!r} opened no menu")
        app.key("escape")
        app.wait(lambda: not app.menu_items(), "the More tabs menu shut")
        tabs += [t for t in more if t not in tabs]
    return tabs


def choose(app, title, combo, item):
    """A combo box's item chosen with the pointer; the combo then shows it."""
    # A window not in front takes the first click to come forward: a second one opens the list.
    e = None
    for _ in range(2):
        click_in(app, title, "AXPopUpButton", combo)
        e = until(lambda: app.find_menu_item(item), 3, 0.15)
        if e:
            break
    if not e:
        raise Failure(f"no {item!r} in the {combo} list: {app.menu_items()}")
    app.click(*centre(e["frame"]))
    app.wait(lambda: (find_in(app, title, "AXPopUpButton", combo) or {}).get("value") == item,
             f"{combo} shows {item}")


def pick_command(app, title, query):
    """Add Command's picker: the first command matching query added, the picker put away."""
    click_in(app, title, "AXButton", "Add Command")
    app.type(query)
    app.key("return")
    app.key("escape")


def open_settings(app, tab=None):
    open_window(app, SETTINGS, "File", "Settings...")
    if tab:
        open_tab(app, SETTINGS, tab)


def no_audio(app):
    texts = [e["value"] or "" for e in app.ax() if e["role"] == "AXStaticText"]
    return any("No audio" in t for t in texts)


# --- the Settings window ------------------------------------------------------------------------


def check_mcp_project(active, settings_dir):
    bridge = os.path.join(os.path.dirname(active.binary), "zonus-mcp")
    with subprocess.Popen([bridge], stdin=subprocess.PIPE, stdout=subprocess.PIPE,
                          env={**os.environ, "ZONUS_SETTINGS_DIR": settings_dir}) as server:
        def send(method, request_id=None, params=None):
            message = {"jsonrpc": "2.0", "method": method}
            if request_id is not None:
                message.update(id=request_id, params=params)
            server.stdin.write((json.dumps(message) + "\n").encode())
            server.stdin.flush()

        def reply(request_id):
            ready, _, _ = select.select([server.stdout], [], [], 10)
            assert ready, f"MCP reply {request_id} timed out"
            response = json.loads(server.stdout.readline())
            assert response.get("id") == request_id and "result" in response, response
            return response["result"]

        try:
            send("initialize", 1, {
                "protocolVersion": "2025-11-25",
                "capabilities": {},
                "clientInfo": {"name": "zonus-gui-test", "version": "1"},
            })
            assert reply(1)["serverInfo"]["name"] == "zonus-mcp"
            send("notifications/initialized")
            send("tools/list", 2, {})
            assert {
                "list_tracks", "describe_project", "describe_track", "describe_device", "check_mix",
                "find", "list_commands", "history_summary", "rename_track", "delete_track",
                "align_bars", "set_tempo_point", "remove_tempo_point", "set_meter",
                "scale_tempo", "ritardando", "follow_tempo",
                "detect_tempo", "detect_bars", "detect_beat_grid",
                "import_audio", "new_project", "save_project",
            } <= {tool["name"] for tool in reply(2)["tools"]}
            send("tools/call", 3, {"name": "list_tracks", "arguments": {}})
            listed = reply(3)["structuredContent"]["tracks"]
            send("tools/call", 4, {"name": "describe_project", "arguments": {}})
            project = reply(4)["structuredContent"]["project"]
            described = project["tracks"]
            assert listed == [{"track_id": t["track_id"], "name": t["name"]} for t in described]
            points_before = root_props(active).get("tempoPoints")
            start_bpm = project["tempo"][0]["bpm"]
            target_bpm = start_bpm * 0.75
            send("tools/call", 5, {"name": "ritardando", "arguments": {
                "range": {"start": 2, "end": 6}, "to_bpm": target_bpm,
            }})
            assert reply(5)["structuredContent"] == {"tool": "ritardando", "changed": True}
            send("tools/call", 6, {"name": "describe_project", "arguments": {}})
            new_tempo = reply(6)["structuredContent"]["project"]["tempo"]
            assert new_tempo[-1] == {"beat": 6, "bpm": target_bpm, "ramp_from_previous": True}
            active.key("cmd+z")
            active.wait(lambda: root_props(active).get("tempoPoints") == points_before,
                        "undo restored the tempo points")
            send("tools/call", 7, {"name": "describe_project", "arguments": {}})
            assert reply(7)["structuredContent"]["project"]["tempo"] == project["tempo"]
            send("tools/call", 8, {"name": "measure", "arguments": {
                "range": {"start": 0.0, "end": 0.25},
            }})
            measured = reply(8)["structuredContent"]
            report = measured["report"]
            assert measured["tool"] == "measure" and measured["track_id"] is None
            assert measured["start_seconds"] == 0.0 and measured["end_seconds"] == 0.25
            assert report["frames"] == report["sample_rate_hz"] / 4
            assert report["sample_peak_dbfs"] is None
            send("tools/call", 9, {"name": "match_loudness", "arguments": {
                "range": {"start": 0.0, "end": 0.5},
                "target_lufs": -14.0, "max_true_peak": -1.0,
            }})
            match = reply(9)["structuredContent"]
            assert match["stop"] == "no_measurable_loudness" and not match["changed"], match
            assert match["applied_round"] == 0 and len(match["rounds"]) == 1
            return listed
        finally:
            if server.poll() is None:
                server.terminate()
                try:
                    server.wait(timeout=3)
                except subprocess.TimeoutExpired:
                    server.kill()


@test(covers=["AI-2 The in-app endpoint", "AI-3 The MCP bridge", "AI-4 Reading the project",
              "AI-5 Tempo tools", "AI-9 The analysis report", "AI-10 The adjust loop"])
def local_agent_requires_opt_in_and_track_deletion_confirmation(app):
    """Settings starts and stops the local endpoint. Only an in-app confirmation deletes a track."""
    app.close()
    # The Unix socket address must fit within macOS's short path limit.
    with tempfile.TemporaryDirectory(prefix="zonus-agent-", dir="/tmp") as settings_dir:
        active = App(app.binary, app.workdir, env={"ZONUS_SETTINGS_DIR": settings_dir})
        try:
            token_path = os.path.join(settings_dir, "agent", "token")
            socket_path = os.path.join(settings_dir, "agent", "socket")
            assert not os.path.exists(socket_path), "the endpoint is off by default"
            open_settings(active, "AI Assistance")
            choose(active, SETTINGS, "Local agent endpoint", "On")
            active.wait(lambda: os.path.exists(token_path), "the endpoint published its token")
            saved = os.path.join(settings_dir, "settings.json")
            active.wait(lambda: (read_json(saved) or {}).get("agentEndpointEnabled"), "the opt-in was saved")
            with open(token_path, encoding="utf-8") as f:
                token = f.read().strip()
            close_window(active, SETTINGS)
            active.menu("Track", "Add Track")
            def track_exists():
                return any(box["props"].get("name") == "Track 1" for box in active.track_boxes())

            active.wait(track_exists, "the new track exists")
            track_id = active.track_box("Track 1")["id"]
            assert {"name": "Track 1", "track_id": track_id} in check_mcp_project(active, settings_dir)
            request = {
                "protocol_version": AGENT_PROTOCOL_VERSION,
                "token": token,
                "request": {"tool": "delete_track", "track_id": track_id},
            }
            for button in ("Cancel", "Delete Track"):
                with socket.socket(socket.AF_UNIX) as client:
                    client.settimeout(10)
                    client.connect(socket_path)
                    client.sendall((json.dumps(request) + "\n").encode())
                    active.answer_alert(button)
                    with client.makefile("rb") as reply:
                        result = json.loads(reply.readline())
                if button == "Cancel":
                    assert result["error"]["code"] == "confirmation_declined", result
                    assert active.track_box("Track 1"), "cancel kept the track"
                else:
                    assert result["status"] == "ok", result
                    active.wait(lambda: not track_exists(), "confirmation deleted the track")
            open_settings(active, "AI Assistance")
            choose(active, SETTINGS, "Local agent endpoint", "Off")
            active.wait(lambda: not os.path.exists(socket_path) and not os.path.exists(token_path),
                        "the endpoint and token were removed")
        finally:
            active.close()


@test(covers=["AI-7 Markers as ranges"])
def local_agent_adds_markers_and_uses_a_named_region_as_a_tempo_range(app):
    """A point and a region appear in the project. The region bounds a tempo edit, and each
    change can be undone through Edit > Undo."""
    app.close()
    with tempfile.TemporaryDirectory(prefix="zonus-agent-", dir="/tmp") as settings_dir:
        active = App(app.binary, app.workdir, env={"ZONUS_SETTINGS_DIR": settings_dir})
        try:
            endpoint = os.path.join(settings_dir, "agent")
            token_path = os.path.join(endpoint, "token")
            open_settings(active, "AI Assistance")
            choose(active, SETTINGS, "Local agent endpoint", "On")
            active.wait(lambda: os.path.exists(token_path), "the endpoint published its token")
            with open(token_path, encoding="utf-8") as f:
                token = f.read().strip()
            close_window(active, SETTINGS)

            def call(tool, **arguments):
                request = {
                    "protocol_version": AGENT_PROTOCOL_VERSION,
                    "token": token,
                    "request": {"tool": tool, **arguments},
                }
                with socket.socket(socket.AF_UNIX) as client:
                    client.settimeout(10)
                    client.connect(os.path.join(endpoint, "socket"))
                    client.sendall((json.dumps(request) + "\n").encode())
                    with client.makefile("rb") as reply:
                        result = json.loads(reply.readline())
                assert result["status"] == "ok", result
                return result["result"]

            def project():
                return call("describe_project")["project"]

            before = project()
            flag = call("add_marker", name="Cue", position=0.5)["marker"]
            region = call("add_region", name="Chorus", start=1.0, end=3.0)["region"]
            assert call("list_regions")["regions"] == [region]
            assert project()["markers"] == [flag, region]
            assert [marker["name"] for marker in root_props(active)["markers"]] == ["Cue", "Chorus"]
            assert call("scale_tempo", range={"region": "Chorus"}, factor=0.75)["changed"]
            assert project()["tempo"] != before["tempo"]
            active.menu("Edit", "Undo")
            active.wait(lambda: project()["tempo"] == before["tempo"], "Undo restored the tempo")
            active.menu("Edit", "Undo")
            active.wait(lambda: project()["markers"] == [flag], "Undo removed only the region")
            active.menu("Edit", "Undo")
            active.wait(lambda: project()["markers"] == before["markers"], "Undo removed the point")
        finally:
            active.close()


@test(covers=["AI-19 Autonomous mode"])
def autonomous_agent_mode_deletes_without_asking_and_the_status_bar_shows_it(app):
    """The status bar shows the endpoint, an agent at work and autonomous mode. Allow for this
    session deletes the next track without a question; turning the mode off asks again."""
    app.close()
    with tempfile.TemporaryDirectory(prefix="zonus-agent-", dir="/tmp") as settings_dir:
        active = App(app.binary, app.workdir, env={"ZONUS_SETTINGS_DIR": settings_dir})
        try:
            token_path = os.path.join(settings_dir, "agent", "token")
            socket_path = os.path.join(settings_dir, "agent", "socket")

            def bar_says(text):
                # The status bar's accessible value carries the agent indicator after the read-outs.
                return any(text in (e.get("value") or "") for e in active.ax())

            assert not bar_says("Agent endpoint on"), "no indicator while the endpoint is off"
            open_settings(active, "AI Assistance")
            choose(active, SETTINGS, "Local agent endpoint", "On")
            active.wait(lambda: os.path.exists(token_path), "the endpoint published its token")
            with open(token_path, encoding="utf-8") as f:
                token = f.read().strip()
            close_window(active, SETTINGS)
            active.wait(lambda: bar_says("Agent endpoint on"), "the status bar shows the endpoint")
            for _ in range(2):
                active.menu("Track", "Add Track")
            names = ("Track 1", "Track 2")
            active.wait(lambda: all(any(b["props"].get("name") == n for b in active.track_boxes())
                                    for n in names), "two new tracks exist")
            ids = [active.track_box(n)["id"] for n in names]

            def delete(track_id, button=None):
                request = {
                    "protocol_version": AGENT_PROTOCOL_VERSION,
                    "token": token,
                    "request": {"tool": "delete_track", "track_id": track_id},
                }
                with socket.socket(socket.AF_UNIX) as client:
                    client.settimeout(10)
                    client.connect(socket_path)
                    client.sendall((json.dumps(request) + "\n").encode())
                    if button:
                        active.answer_alert(button)
                    with client.makefile("rb") as reply:
                        return json.loads(reply.readline())

            result = delete(ids[0], "Allow for this session")
            assert result["status"] == "ok", result
            active.wait(lambda: bar_says("Agent active \u00b7 deletions allowed"),
                        "the status bar shows an active agent in autonomous mode")
            assert "Autonomous agent mode" in active.state()["title"]
            result = delete(ids[1])
            assert result["status"] == "ok", result
            active.wait(lambda: not any(b["props"].get("name") == "Track 2"
                                        for b in active.track_boxes()),
                        "autonomous mode deleted the track without a question")

            open_settings(active, "AI Assistance")
            choose(active, SETTINGS, "Autonomous mode", "Off")
            active.wait(lambda: not bar_says("deletions allowed"), "the indicator left autonomous mode")
            choose(active, SETTINGS, "Local agent endpoint", "Off")
            active.wait(lambda: not bar_says("Agent "), "no indicator once the endpoint is off")
        finally:
            active.close()


def write_tone(path, rate=48000, seconds=0.5):
    """A mono 16-bit sine, enough for the importer to read."""
    frames = b"".join(struct.pack("<h", int(8000 * math.sin(2 * math.pi * 440 * i / rate)))
                      for i in range(int(rate * seconds)))
    with wave.open(path, "wb") as f:
        f.setnchannels(1)
        f.setsampwidth(2)
        f.setframerate(rate)
        f.writeframes(frames)


@test(covers=["AI-20 Direct audio import and project files"])
def local_agent_creates_imports_and_saves_a_project_without_dialogs(app):
    """new_project, import_audio and save_project run without a chooser or a question. A file
    that cannot be read is reported and the rest is imported on its own track as one undo step;
    New refuses while the import is unsaved, and the saved folder holds the project and its media."""
    app.close()
    with tempfile.TemporaryDirectory(prefix="zonus-agent-", dir="/tmp") as settings_dir:
        active = App(app.binary, app.workdir, env={"ZONUS_SETTINGS_DIR": settings_dir})
        try:
            endpoint = os.path.join(settings_dir, "agent")
            token_path = os.path.join(endpoint, "token")
            open_settings(active, "AI Assistance")
            choose(active, SETTINGS, "Local agent endpoint", "On")
            active.wait(lambda: os.path.exists(token_path), "the endpoint published its token")
            with open(token_path, encoding="utf-8") as f:
                token = f.read().strip()
            close_window(active, SETTINGS)

            def call(tool, **arguments):
                request = {
                    "protocol_version": AGENT_PROTOCOL_VERSION,
                    "token": token,
                    "request": {"tool": tool, **arguments},
                }
                with socket.socket(socket.AF_UNIX) as client:
                    client.settimeout(30)
                    client.connect(os.path.join(endpoint, "socket"))
                    client.sendall((json.dumps(request) + "\n").encode())
                    with client.makefile("rb") as reply:
                        return json.loads(reply.readline())

            def has_track(track_id):
                return any(b["id"] == track_id for b in active.track_boxes())

            result = call("new_project")
            assert result["status"] == "ok", result
            tone = os.path.join(settings_dir, "tone.wav")
            write_tone(tone)
            missing = os.path.join(settings_dir, "missing.wav")
            result = call("import_audio", paths=[tone, missing], position_seconds=1.0)
            assert result["status"] == "ok", result
            imported = result["result"]["imported"]
            assert [os.path.realpath(i["path"]) for i in imported] == [os.path.realpath(tone)]
            failures = result["result"]["failures"]
            assert [os.path.realpath(f["path"]) for f in failures] == [os.path.realpath(missing)]
            track_id = imported[0]["track_id"]
            active.wait(lambda: has_track(track_id), "the import made its track")
            active.menu("Edit", "Undo")
            active.wait(lambda: not has_track(track_id), "one Undo removed the import")
            active.menu("Edit", "Redo")
            active.wait(lambda: has_track(track_id), "Redo restored the import")

            result = call("new_project")
            assert result["error"] == {"code": "refused", "error": {"code": "unsaved_changes"}}, result
            assert has_track(track_id), "the refused New kept the project"

            folder = os.path.join(settings_dir, "Band.zproj")
            result = call("save_project", folder=folder)
            assert result["status"] == "ok", result
            assert os.path.realpath(result["result"]["folder"]) == os.path.realpath(folder)
            assert os.path.isfile(os.path.join(folder, "project.json"))
            assert os.listdir(os.path.join(folder, "media")), "the media was copied in"
            result = call("new_project")
            assert result["status"] == "ok", result
            active.wait(lambda: not has_track(track_id), "New replaced the saved project")
        finally:
            active.close()


@test(covers=["Settings window"])
def settings_opens_once_and_its_close_button_puts_it_away(app):
    """File > Settings... opens one Settings window with every page; × closes it. Asked for again
    while it is open, it opens none more and comes to the front (C++ `toFront`)."""
    open_settings(app)
    tabs = all_tabs(app, SETTINGS)
    for t in ("Shortcuts", "MIDI Control", "Appearance", "Playback", "Metronome", "Editing", "Toolbar",
              "Context Menus", "Menus", "Macros", "AI Assistance"):
        assert t in tabs, f"tab {t} in {tabs}"
    close_window(app, SETTINGS)
    app.wait(lambda: len(app.state()["windows"]) == 1, "only the main window left")
    open_settings(app)
    # The menu bar is the main window's: choosing from it brings the main window forward.
    app.menu("File", "Settings...")
    n = count_windows(app, SETTINGS)
    assert n == 1, f"one Settings window after the command twice, saw {n}"
    wins = app.state()["windows"]
    assert len(wins) == 2, f"the main window and Settings: {wins}"
    # The AX tree lists the windows front to back.
    front = lambda: next((w["name"] for w, _ in windows(app.ax()) if w["role"] == "AXWindow"), None)  # noqa: E731
    if not until(lambda: front() == SETTINGS, 3, 0.3):
        # Known app defect (2026-10-24): `settings_command` returns early when the window exists,
        # so it stays behind the main window the menu bar belongs to; C++ called toFront.
        raise Failure(f"File > Settings... with Settings open left {front()!r} in front, Settings behind it")


@test(covers=["Theming", "Settings window"])
def a_theme_chosen_is_stored_and_kept_by_the_next_start(app):
    """Appearance > Theme: Light chosen is in ui.json at once and is the theme the next start shows."""
    open_settings(app, "Appearance")
    before = find_in(app, SETTINGS, "AXPopUpButton", "Theme")["value"]
    assert before == "Dark", f"the C++ app's theme at a first start, saw {before!r}"
    choose(app, SETTINGS, "Theme", "Light")
    ui = app.wait(lambda: (lambda u: u if u.get("theme") == "light" else None)(ui_json(app)),
                  "ui.json says light")
    assert ui.get("themeFollowsSystem") is False, f"a theme chosen by hand does not follow: {ui.get('themeFollowsSystem')}"
    second = restart(app)
    try:
        open_settings(second, "Appearance")
        shown = wait_in(second, SETTINGS, "AXPopUpButton", "Theme")["value"]
        assert shown == "Light", f"the next start wears Light, its page shows {shown!r}"
    finally:
        second.close()


@test(covers=["Theming"])
def following_the_system_and_its_picks_are_stored(app):
    """Follow the system's appearance switched on, and the dark pick set to High Contrast, both in ui.json."""
    open_settings(app, "Appearance")
    follow = wait_in(app, SETTINGS, "AXCheckBox", "Follow the system's appearance")
    assert follow["value"] in ("0", None), f"not following at a first start: {follow['value']!r}"
    app.click(*centre(follow["frame"]))
    app.wait(lambda: ui_json(app).get("themeFollowsSystem") is True, "ui.json follows the system")
    choose(app, SETTINGS, "Theme when the system is dark", "High Contrast")
    app.wait(lambda: ui_json(app).get("themeDark") == "high-contrast",
             "ui.json's dark pick is high-contrast")


@test(covers=["Global UI scale", "Settings window"])
def the_ui_scale_resizes_every_window_and_is_kept(app):
    """Appearance > UI scale 125 %: the main window's buttons grow at once, ui.json keeps 1.25, and
    the next start comes up at that scale."""
    base = app.wait_for("AXButton", "Add Track")["frame"][3]
    open_settings(app, "Appearance")
    choose(app, SETTINGS, "UI scale", "125%")
    app.wait(lambda: ui_json(app).get("uiScale") == 1.25, "ui.json's uiScale is 1.25")
    grown = app.wait(lambda: (lambda h: h if abs(h / base - 1.25) < 0.08 else None)(
        app.find("AXButton", "Add Track")["frame"][3]), f"Add Track {base} px tall grew by 1.25")
    second = restart(app)
    try:
        h = second.wait_for("AXButton", "Add Track")["frame"][3]
        assert abs(h / base - 1.25) < 0.08, f"the next start at 125 %: Add Track {h} px, {base} px at 100 %, {grown} before"
    finally:
        second.close()


# --- Shortcuts -----------------------------------------------------------------------------------

def give_redo_a_key(app):
    """Settings > Shortcuts (where it opens): Redo found by the filter, chosen, and given ⇧⌘K."""
    open_settings(app)
    field = wait_in(app, SETTINGS, "AXTextField")
    app.click(*centre(field["frame"]))
    app.type("redo")
    # A command's row is indented under its menu's ("      Redo    ⇧⌘Z"); a hint is not.
    row = app.wait(lambda: next((e for e in window_elements(app, SETTINGS) if e["role"] == "AXStaticText"
                                 and (e["value"] or "").startswith(" ")
                                 and (e["value"] or "").strip().startswith("Redo")), None), "Redo's row listed")
    app.click(*centre(row["frame"]))
    click_in(app, SETTINGS, "AXButton", "Add Key...")
    app.key("cmd+shift+k")
    wanted = {"command": REDO, "key": "shift + command + K"}
    app.wait(lambda: wanted in keymap_json(app).get("add", []), f"keymap.json adds {wanted}")


@test(covers=["Commands, shortcuts & menus", "Settings window"])
def a_key_given_in_shortcuts_runs_its_command_after_a_restart(app):
    """⇧⌘K given to Redo in Settings > Shortcuts is saved in keymap.json; the next start redoes on it."""
    give_redo_a_key(app)
    close_window(app, SETTINGS)
    second = restart(app)
    try:
        n = len(second.state()["tracks"])
        second.key("cmd+t")
        second.wait(lambda: len(second.state()["tracks"]) == n + 1, "⌘T added a track")
        second.key("cmd+z")
        second.wait(lambda: len(second.state()["tracks"]) == n, "⌘Z took it back")
        second.key("cmd+shift+k")
        second.wait(lambda: len(second.state()["tracks"]) == n + 1, "⇧⌘K, Redo's new key, redid it")
    finally:
        second.close()


@test(covers=["Commands, shortcuts & menus"])
def reset_to_defaults_asks_then_takes_the_key_away(app):
    """Reset to Defaults asks first; Reset leaves keymap.json with nothing added."""
    give_redo_a_key(app)
    click_in(app, SETTINGS, "AXButton", "Reset to Defaults")
    # An alert is up: the AX tree only until it is gone.
    app.answer_alert("Reset")
    if not until(lambda: not app.find("AXButton", "Reset"), 6, 0.25):
        raise Failure("the Reset to defaults alert stayed up")
    app.wait(lambda: keymap_json(app).get("add") == [], f"keymap.json adds nothing: {keymap_json(app)}")


# --- Macros, Context Menus, Toolbar, MIDI Control --------------------------------------------------

@test(covers=["Commands, shortcuts & menus"])
def a_macro_built_with_the_command_picker_runs_from_the_edit_menu(app):
    """Settings > Macros: New makes Macro 1, the picker gives it Add Track, and Edit > Macros >
    Macro 1 then adds a track."""
    open_settings(app, "Macros")
    click_in(app, SETTINGS, "AXButton", "New")
    app.wait(lambda: [m.get("name") for m in (ui_json(app).get("macros") or {}).get("items", [])] == ["Macro 1"],
             "ui.json holds Macro 1")
    pick_command(app, SETTINGS, "add track")
    app.wait(lambda: [m.get("steps") for m in (ui_json(app).get("macros") or {}).get("items", [])] == [[ADD_TRACK]],
             f"Macro 1's steps are [Add Track ({ADD_TRACK})]")
    close_window(app, SETTINGS)
    n = len(app.state()["tracks"])
    app.menu("Edit", "Macros")
    item = until(lambda: app.find_menu_item("Macro 1"), 4, 0.15)
    if not item:
        # Known app defect (2026-10-24): the menu bar expands only the plug-in placeholders
        # (plugin_menu::expand); Edit > Macros shows the macros placeholder as a literal item.
        items = app.menu_items()
        app.key("escape")
        app.key("escape")
        raise Failure(f"Edit > Macros does not list Macro 1 (ui.json holds it); the menu shows {items}")
    app.click(*centre(item["frame"]))
    app.wait(lambda: len(app.state()["tracks"]) == n + 1, "the macro added a track")


def track_menu(app, name):
    """The items of a track header's context menu, the menu put away."""
    row = app.track(name)
    rect = row["slots"].get("name") or row["header"]
    app.right_click(*centre(rect))
    items = app.wait(lambda: app.menu_items(), f"{name}'s menu opened")
    app.key("escape")
    app.wait(lambda: not app.menu_items(), "the menu closed")
    return items


@test(covers=["Commands, shortcuts & menus"])
def a_command_added_to_the_track_context_menu_shows_there(app):
    """Settings > Context Menus: Undo added to the Track section is in ui.json and on a track
    header's menu."""
    app.key("cmd+t")
    app.wait(lambda: any(t["name"] == "Track 1" for t in app.tracks()), "Track 1 on screen")
    before = track_menu(app, "Track 1")
    assert "Undo" not in before, f"no Undo on the track menu before: {before}"
    open_settings(app, "Context Menus")
    choose(app, SETTINGS, "Menu", "Track")
    pick_command(app, SETTINGS, "undo")
    app.wait(lambda: holds_id(ui_json(app).get("contextMenus"), UNDO),
             f"ui.json's contextMenus hold Undo ({UNDO})")
    close_window(app, SETTINGS)
    after = track_menu(app, "Track 1")
    assert "Undo" in after, f"Undo on the track menu: {after}"


def undo_buttons(app):
    return sum(1 for e in app.ax() if e["role"] == "AXButton" and e["name"] == "Undo")


@test(covers=["Docking", "Commands, shortcuts & menus"])
def a_toolbar_is_made_given_a_button_hidden_and_deleted(app):
    """Settings > Toolbar: New makes "Toolbar" with a strip in the main window, a command picked shows
    there as a button; Show toolbar hides and shows it; Delete takes it away; ui.json follows."""
    names = lambda: [t.get("name") for t in ui_json(app).get("toolbars") or []]  # noqa: E731
    base = undo_buttons(app)
    open_settings(app, "Toolbar")
    click_in(app, SETTINGS, "AXButton", "New")
    app.key("return")
    app.wait(lambda: "Toolbar" in names(), "ui.json lists the new toolbar")
    pick_command(app, SETTINGS, "undo")
    app.wait(lambda: undo_buttons(app) == base + 1, f"an Undo button on the new strip ({base} before)")
    click_in(app, SETTINGS, "AXCheckBox", "Show toolbar")
    app.wait(lambda: undo_buttons(app) == base, "the strip hidden")
    click_in(app, SETTINGS, "AXCheckBox", "Show toolbar")
    app.wait(lambda: undo_buttons(app) == base + 1, "the strip shown again")
    click_in(app, SETTINGS, "AXButton", "Delete")
    app.wait(lambda: "Toolbar" not in names(), "ui.json no longer lists it")
    app.wait(lambda: undo_buttons(app) == base, "its strip gone")


@test(covers=["MIDI control surface", "Settings window"])
def midi_control_learn_listens_and_stops(app):
    """Settings > MIDI Control: the device list is there; Learn listens, a second press stops."""
    open_settings(app, "MIDI Control")
    wait_in(app, SETTINGS, "AXPopUpButton", "Device")
    wait_in(app, SETTINGS, "AXPopUpButton", "Configuration")
    click_in(app, SETTINGS, "AXButton", "Learn")
    listening = "Listening…"
    wait_in(app, SETTINGS, "AXButton", listening)
    click_in(app, SETTINGS, "AXButton", listening)
    wait_in(app, SETTINGS, "AXButton", "Learn")


# --- Audio Settings and Measure Latency -----------------------------------------------------------

def open_audio_settings(app):
    if no_audio(app):
        raise Skip("no audio device runs on this machine")
    open_window(app, AUDIO, "File", "Audio Settings...")


@test(covers=['All-devices I/O table + designated "main"'])
def audio_settings_lists_every_device_with_the_main_one_ticked(app):
    """File > Audio Settings... opens once; its table has a row per device (a buffer each) with the
    running device ticked in and out and as main."""
    open_audio_settings(app)
    app.menu("File", "Audio Settings...")
    assert count_windows(app, AUDIO) == 1, "opened once"
    els = window_elements(app, AUDIO)
    buffers = [e["name"] for e in els if e["role"] == "AXPopUpButton" and e["name"].startswith("Buffer of ")]
    boxes = [e["value"] for e in els if e["role"] == "AXCheckBox"]
    assert buffers, f"a buffer per device row: {sorted({e['role'] + ':' + (e['name'] or '') for e in els})}"
    assert boxes.count("1") >= 1, f"the running device ticked: {boxes}"
    tabs = [e["name"] for e in els if e["role"] == "AXRadioButton"]
    assert "Devices" in tabs and "Channels & Busses" in tabs, tabs
    rate = find_in(app, AUDIO, "AXPopUpButton", "Sample rate (project)")
    assert rate and (rate["value"] or "").split()[0].isdigit(), f"the project's rate shown: {rate}"
    close_window(app, AUDIO)


@test(covers=['All-devices I/O table + designated "main"'])
def a_bus_added_is_stored_with_the_main_device(app):
    """Channels & Busses > + Stereo bus adds a bus to settings.json, which names the main device."""
    open_audio_settings(app)
    devices = [e["name"][len("Buffer of "):] for e in window_elements(app, AUDIO)
               if e["role"] == "AXPopUpButton" and e["name"].startswith("Buffer of ")]
    open_tab(app, AUDIO, "Channels & Busses")
    # settings.json keeps the audio setup under "io".
    io = lambda: settings_json(app).get("io") or {}  # noqa: E731
    busses = lambda s: len(s.get("inputBusses") or []) + len(s.get("outputBusses") or [])  # noqa: E731
    before = busses(io())
    click_in(app, AUDIO, "AXButton", "+ Stereo bus")
    s = app.wait(lambda: (lambda s: s if busses(s) == before + 1 else None)(io()),
                 f"settings.json's io has one bus more than {before}")
    main = s.get("outputDevice")
    assert main and main in devices, f"settings.json names the main device {main!r}, one of {devices}"


@test(covers=['All-devices I/O table + designated "main"'])
def importing_settings_applies_the_format_and_says_so(app):
    """Audio Settings: Import settings... with a file naming the running main device, its rate and a
    record bit depth of 16: the project's bit depth shows 16 and the status says where the settings
    came from (C++ `DevicesTableComponent::importSettings`). The main device and its rate are the
    running ones, so no hardware is reopened on another."""
    open_audio_settings(app)
    devices = [e["name"][len("Buffer of "):] for e in window_elements(app, AUDIO)
               if e["role"] == "AXPopUpButton" and e["name"].startswith("Buffer of ")]
    rate = find_in(app, AUDIO, "AXPopUpButton", "Sample rate (project)")
    assert devices and rate, f"a device row and the project's rate: {devices} {rate}"
    ticked = [e for e in window_elements(app, AUDIO) if e["role"] == "AXCheckBox" and e["value"] == "1"]
    assert ticked, "the running device is ticked"
    path = os.path.join(app.workdir, "imported-audio-settings.json")
    with open(path, "w", encoding="utf-8") as f:
        json.dump({"outputDevice": devices[0], "inputDevice": "", "sampleRate": float(rate["value"].split()[0]),
                   "recordBitDepth": 16}, f)
    click_in(app, AUDIO, "AXButton", "Import settings...")
    app.choose_path(path)
    wait_in(app, AUDIO, "AXStaticText", value="Imported audio settings from imported-audio-settings.json")
    depth = wait_in(app, AUDIO, "AXPopUpButton", "Record bit depth (project)")
    assert (depth["value"] or "").startswith("16"), f"the bit depth the file named: {depth}"
    close_window(app, AUDIO)


@test(covers=["Per-device **automatic** round-trip latency measurement"])
def measure_latency_opens_its_window_for_the_main_device(app):
    """Audio Settings: Measure latency... waits for an input (a round trip needs one); an input
    device ticked In, it opens the Measure Latency window, ready; × closes it and Audio Settings
    stays. (Nothing is measured: that plays a chirp.)"""
    open_audio_settings(app)
    measure = wait_in(app, AUDIO, "AXButton", "Measure latency...")
    assert not measure["enabled"], "no input enabled at a first start: nothing to measure through"
    # The table's In column: the checkboxes under its "In" heading; an input device's row has one
    # there and none under Out.
    heading = wait_in(app, AUDIO, "AXStaticText", value="In")
    col = centre(heading["frame"])[0]
    ins = [e for e in window_elements(app, AUDIO) if e["role"] == "AXCheckBox" and e["frame"]
           and abs(centre(e["frame"])[0] - col) < 16 and e["value"] == "0"]
    if not ins:
        raise Skip("no input device to tick In")
    app.click(*centre(ins[-1]["frame"]))
    app.wait(lambda: (find_in(app, AUDIO, "AXButton", "Measure latency...") or {}).get("enabled"),
             "Measure latency... available once an input is on", 10)
    click_in(app, AUDIO, "AXButton", "Measure latency...")
    app.wait(lambda: count_windows(app, LATENCY) == 1, "the Measure Latency window opened")
    wait_in(app, LATENCY, "AXButton", "Measure")
    close_window(app, LATENCY)
    assert count_windows(app, AUDIO) == 1, "Audio Settings still open"


# --- Project Settings ------------------------------------------------------------------------------

def root_props(app):
    return next(b for b in app.boxes("Root"))["props"]


@test(covers=["Settings window"])
def project_settings_store_the_pan_law_in_the_project_as_one_undo_step(app):
    """File > Project Settings...: a pan law chosen is the project's, and Undo takes it back. Asked
    for again while it is open, it opens none more and comes to the front (C++ `toFront`)."""
    open_window(app, PROJECT, "File", "Project Settings...")
    tabs = [e["name"] for e in window_elements(app, PROJECT) if e["role"] == "AXRadioButton"]
    assert all(t in tabs for t in ("Audio", "Comping", "Timeline", "Metronome")), tabs
    law = root_props(app).get("panLaw", 0)
    shown = wait_in(app, PROJECT, "AXPopUpButton", "Pan law")["value"]
    target = "-6 dB (linear)" if shown != "-6 dB (linear)" else "0 dB (balance)"
    choose(app, PROJECT, "Pan law", target)
    changed = app.wait(lambda: (lambda v: v if v != law else None)(root_props(app).get("panLaw", 0)),
                       f"the project's panLaw changed from {law}")
    assert app.state()["dirty"], "the project is modified"
    app.menu("Edit", "Undo")
    app.wait(lambda: root_props(app).get("panLaw", 0) == law, f"Undo put panLaw {changed} back to {law}")
    # The menu bar is the main window's: choosing from it brings the main window forward.
    app.menu("File", "Project Settings...")
    assert count_windows(app, PROJECT) == 1, "opened once"
    front = until(lambda: (lambda f: f if f == PROJECT else None)(
        next((w["name"] for w, _ in windows(app.ax()) if w["role"] == "AXWindow"), None)), 3, 0.3)
    if front != PROJECT:
        # Known app defect (2026-10-24): the command returns early when the window exists, so it
        # stays behind the main window; C++ called toFront (MainComponentWindows.cpp).
        raise Failure("File > Project Settings... with it open left the main window in front, Project Settings behind it")
    close_window(app, PROJECT)


# --- File > Open Recent ----------------------------------------------------------------------------

def recent_label(path):
    """The menu's row for path (recent_projects::label)."""
    name, parent = os.path.basename(path), os.path.basename(os.path.dirname(path))
    text = f"{name}   —  {parent}" if parent else name
    return text if os.path.exists(path) else text + "  (missing)"


@test(covers=["Crash recovery"])
def an_unsaved_track_is_offered_and_recovered_after_a_crash(app):
    """An app ended with an unsaved track: the next start asks, and Recover brings the track back."""
    app.key("cmd+t")
    app.wait(lambda: app.state()["dirty"], "modified")
    kept = os.path.join(app.settings_dir, "Recovery")

    def states():
        return [d for d, _, files in os.walk(kept) if "state.json" in files and os.path.basename(d).isdigit()]
    app.wait(states, "the unsaved state kept", 10.0)
    second = restart(app, keep_unsaved=True)
    try:
        second.answer_alert("Recover")
        second.wait(lambda: second.state()["dirty"], "recovered, unsaved")
        second.track_box("Track 1")
        assert states(), "kept until it is saved"
    finally:
        second.close()


@test(covers=["Recent projects"])
def a_saved_project_is_in_open_recent_after_a_restart_and_clear_empties_it(app):
    """Save As puts the project first in ui.json's recent list; the next start's File > Open Recent
    opens it; Clear Recent Projects empties the list."""
    app.key("cmd+t")
    app.wait(lambda: app.state()["dirty"], "modified")
    target = os.path.join(app.workdir, "saved", "first.zproj")
    os.makedirs(os.path.dirname(target), exist_ok=True)
    app.menu("File", "Save As...")
    app.choose_path(target)
    app.wait(lambda: not app.state()["dirty"], "saved")
    recent = app.wait(lambda: ui_json(app).get("recentProjects"), "ui.json lists a recent project")
    assert os.path.realpath(recent[0]) == os.path.realpath(target), f"first is {target}: {recent}"
    second = restart(app)
    try:
        assert second.state()["name"] == "Untitled", second.state()["name"]
        second.menu("File", "Open Recent", recent_label(recent[0]))
        second.wait(lambda: second.state()["name"] == "first", "first.zproj opened from Open Recent")
        second.track_box("Track 1")  # the track saved with it
        second.menu("File", "Open Recent", "Clear Recent Projects")
        second.wait(lambda: ui_json(second).get("recentProjects") == [], "ui.json's list emptied")
    finally:
        second.close()
