"""Plug-ins and the panels around them: the Plug-in menu, the scan (out of process) and hosted
plug-ins, devices this machine cannot make, the Browser (Files, Project Media, Presets, the
audition bar) and the Inspector.

The scan tests are slow: each test starts with its own empty settings folder, so the app's
start-up scan loads every plug-in file on this Mac (in a child process each) before its list exists.
"""

import json
import os
import re
import subprocess
import time
import uuid

from harness import Failure, Skip, centre, corpus_copy, sine_wav, test

from suites.fx import (PLAIN, add_built_in, ax_windows, chain_of, fx_geometry, first_block_point,
                       plugin_menu, select_track, undo, wait_window, window_or_alert)

SCAN_TIMEOUT = 600.0
PLUGIN_DIRS = [os.path.expanduser(p) for p in (
    "/Library/Audio/Plug-Ins/CLAP", "~/Library/Audio/Plug-Ins/CLAP", "/Library/Audio/Plug-Ins/VST3",
    "~/Library/Audio/Plug-Ins/VST3", "/Library/Audio/Plug-Ins/LV2", "~/Library/Audio/Plug-Ins/LV2")]


# --- the AX tree ----------------------------------------------------------------------------------

def texts(app, tree=None):
    return [e["value"] for e in (tree or app.ax()) if e["role"] == "AXStaticText" and e["value"]]


def text_matching(app, pattern, timeout=10.0):
    """The first static text matching pattern, waited for."""
    rx = re.compile(pattern)
    return app.wait(lambda: next((t for t in texts(app) if rx.search(t)), None), f"a text matching {pattern!r}", timeout)


def press_tab(app, name):
    """A tab of a tab bar, by its name (whatever role the platform gives a tab); the tab."""
    e = app.wait(lambda: next((e for e in app.ax() if e["name"] == name
                               and e["role"] in ("AXRadioButton", "AXTab", "AXButton")), None), f"the {name} tab", 10)
    app.press(e["role"], name)
    return e


def list_below(app, role, name, tree=None):
    """The list right below the named element (a Browser tab's list), its frame."""
    tree = tree or app.ax()
    a = app.find(role, name, tree=tree)
    if not a:
        raise Failure(f"no {role} {name!r}")
    return list_below_frame(a["frame"], tree)


def list_below_frame(anchor, tree, required=True):
    """The frame of the nearest list below the anchor rectangle, overlapping it across."""
    ax, ay, aw, ah = anchor
    lists = [e for e in tree if e["role"] == "AXList" and e["frame"] and e["frame"][3] > 0
             and e["frame"][1] >= ay + ah - 1 and e["frame"][0] < ax + aw and e["frame"][0] + e["frame"][2] > ax]
    if not lists:
        if not required:
            return None
        raise Failure(f"no list below {anchor}")
    return min(lists, key=lambda e: e["frame"][1])["frame"]


def row_point(frame, i, row_h):
    return frame[0] + 40, frame[1] + row_h * i + row_h / 2


def show_panel(app, item, panel):
    app.menu("View", item)
    app.wait(lambda: panel in app.state()["shown"], f"View > {item} showed {panel}")


def clips(app):
    return [b["id"] for b in app.boxes("AudioClip")]


# --- the Plug-in menu -----------------------------------------------------------------------------

@test(project=PLAIN, covers=["Add + edit plugins from the UI"])
def the_plug_in_menu_with_no_track_selected_says_so_and_adds_nothing(app):
    """Plug-in > Add Compressor with no track selected: an alert says to select one; nothing added."""
    assert app.state()["view"]["selected_tracks"] == [], app.state()["view"]
    plugin_menu(app, "Add Compressor to selected track")
    app.wait(lambda: any("Click a track header first" in t for t in texts(app)), "the alert's advice", 10)
    app.answer_alert("OK")
    devices = app.boxes("Device")
    assert devices == [], f"nothing added: {devices}"


@test(project=PLAIN, covers=["Add + edit plugins from the UI", "Per-device UI"])
def the_plug_in_menu_adds_a_built_in_device_and_opens_its_window(app):
    """Plug-in > Add Compressor to selected track puts a compressor on Tone A and opens its window;
    one undo takes it off."""
    select_track(app, "Tone A")
    device = add_built_in(app, "Compressor")
    assert chain_of(app, "Tone A") == [device], chain_of(app, "Tone A")
    assert app.props(device).get("deviceId") == "compressor", app.props(device)
    wait_window(app, device)
    undo(app)
    app.wait(lambda: chain_of(app, "Tone A") == [], "one undo took it off")


@test(covers=["Add + edit plugins from the UI"])
def the_plug_in_menu_lists_the_bundled_devices(app):
    """The app bundle carries the device library, and the Plug-in menu lists its devices."""
    bundle = os.path.join(os.path.dirname(os.path.dirname(app.binary)), "PlugIns", "ZonusDevices.clap")
    assert os.path.isdir(bundle), f"the device library in the bundle: {bundle}"
    app.press("AXMenuItem", "Plug-in")
    items = app.wait(lambda: app.menu_items(), "the Plug-in menu open", 10)
    adds = [i for i in items if i.startswith("Add ") and i.endswith(" to selected track")]
    app.key("escape")
    assert len(adds) > 40, f"the built-ins: {len(adds)} of {items[:8]}..."
    for item in ("Scan for Plug-ins...", "Get JSFX Effects..."):
        assert item in items, f"{item} in {items[-6:]}"


# --- devices this machine cannot make -------------------------------------------------------------

def with_missing_plugin(folder):
    """audio-plain with a plug-in on Tone A that no scan finds: a stand-in when it opens."""
    src = corpus_copy(PLAIN, folder)
    path = os.path.join(os.path.dirname(src), "missing-plugin.zproj")
    os.rename(src, path)
    # The undo log describes the corpus's graph, not this one.
    hist = os.path.join(path, "project.history.json")
    if os.path.exists(hist):
        os.remove(hist)
    pj = os.path.join(path, "project.json")
    with open(pj, encoding="utf-8") as f:
        data = json.load(f)
    boxes = data["graph"]["boxes"]
    tone = next(b for b in boxes if b["type"] == "Track" and b["props"].get("name") == "Tone A")
    tree = next(b for b in boxes if b["id"] == tone["props"]["fxTrees"][0])
    dev = uuid.uuid4().hex
    boxes.append({"id": dev, "type": "Device", "props": {
        "pluginId": "VST3-Not Here-0-0", "name": "Not Here", "mix": 1.0, "bypass": False,
        "muted": False, "soloed": False}})
    tree["props"]["fx"] = [dev]
    tree["props"]["fxTree"] = {"k": 1, "c": [{"k": 0, "d": dev}]}
    with open(pj, "w", encoding="utf-8") as f:
        json.dump(data, f, indent=1)
    return path, dev


def open_with_report(app):
    """The generated project opened through File > Open...; its report seen through the AX tree
    alone (no probe while the alert is up) and put off with Later. (path, device, report texts)"""
    path, dev = with_missing_plugin(app.workdir)
    app.menu("File", "Open...")
    # The report follows the panel at once: the panel's closing is not waited for apart.
    app.choose_path(path, wait_closed=False)
    app.wait_for("AXButton", "Later", timeout=20)
    tree = app.ax()
    said = texts(app, tree)
    buttons = [e["name"] for e in tree if e["role"] == "AXButton"]
    app.answer_alert("Later")
    app.wait(lambda: any(t["name"] == "Tone A" for t in app.tracks()), "the project open")
    return path, dev, said, buttons


@test(covers=["Missing devices are shown"])
def a_project_with_a_missing_plug_in_says_so_and_keeps_it(app):
    """Opening a project whose plug-in is not installed reports it, with Scan and Later; Later keeps
    the device in the project, settings and all."""
    _, dev, said, buttons = open_with_report(app)
    assert any("1 device not installed" in t for t in said), f"the report's title: {said}"
    assert any("Not Here" in t and "Tone A" in t for t in said), f"names the device and its track: {said}"
    assert "Scan for Plug-ins" in buttons, f"a hosted plug-in offers the scan: {buttons}"
    assert app.box(dev) is not None, "the device kept"
    assert chain_of(app, "Tone A") == [dev], chain_of(app, "Tone A")


@test(covers=["Missing devices are shown", "FX panel"])
def a_stand_in_offers_the_scan_and_edit_explains_it_and_removes_it(app):
    """The stand-in selected in the FX panel offers Scan for Plug-ins in its strip; Edit explains it
    is not installed, and Remove from Chain takes it out in one undo step."""
    _, dev, _, _ = open_with_report(app)
    select_track(app, "Tone A")
    g = fx_geometry(app, "Tone A")
    app.click(*first_block_point(g))
    app.wait_for("AXButton", "Scan for Plug-ins", timeout=10)
    app.button("Edit")
    app.wait_for("AXButton", "Remove from Chain", timeout=10)
    said = texts(app)
    assert any("Not Here is not installed" in t for t in said), f"the notice: {said}"
    app.answer_alert("Remove from Chain")
    app.wait(lambda: chain_of(app, "Tone A") == [], "removed from the chain")
    undo(app)
    app.wait(lambda: chain_of(app, "Tone A") == [dev], "one undo put it back")


# --- the Browser ----------------------------------------------------------------------------------

def with_sounds(folder):
    """audio-plain, and a folder of two tones the Browser's Files tab opens on (ui.json's last folder,
    in the test's own settings folder)."""
    project = corpus_copy(PLAIN, folder)
    sounds = os.path.join(folder, "sounds")
    sine_wav(os.path.join(sounds, "a-tone.wav"), seconds=1.0, hz=330.0)
    sine_wav(os.path.join(sounds, "b-tone.wav"), seconds=1.0, hz=550.0)
    settings = os.path.join(folder, "settings")
    os.makedirs(settings, exist_ok=True)
    with open(os.path.join(settings, "ui.json"), "w", encoding="utf-8") as f:
        json.dump({"browserLastFolder": sounds}, f)
    return project


@test(project=with_sounds, covers=["Browser"])
def the_files_tab_lists_its_folder_and_a_double_click_imports_the_file(app):
    """View > Browser opens on the last folder; a double click on a file imports it as a clip."""
    show_panel(app, "Browser", "browser")
    text_matching(app, r"sounds$")
    frame = list_below(app, "AXButton", "Up")
    before = clips(app)
    app.double_click(*row_point(frame, 0, 22))
    new = app.wait(lambda: [c for c in clips(app) if c not in before], "a clip imported", 20)
    assert len(new) == 1, new


@test(project=with_sounds, covers=["Browser"])
def the_audition_bar_plays_the_chosen_file_without_importing_it(app):
    """A file chosen in the Files tab and ▶ pressed: the audition bar names it; nothing imported."""
    show_panel(app, "Browser", "browser")
    text_matching(app, r"sounds$")
    frame = list_below(app, "AXButton", "Up")
    before = clips(app)
    app.click(*row_point(frame, 1, 22))
    app.button("▶")
    text_matching(app, r"^b-tone")
    app.button("■")
    assert clips(app) == before, f"an audition imports nothing: {before} -> {clips(app)}"


@test(project=with_sounds, covers=["Browser"])
def the_project_media_tab_lists_the_sources_and_a_double_click_places_one(app):
    """A file imported from the Files tab is listed in Project Media; a double click on it there
    places it again. (The corpus's own clips name no source file -- their audio was made in the
    project -- and the pool lists sources by file, as C++ `buildMediaPool` did.)"""
    show_panel(app, "Browser", "browser")
    text_matching(app, r"sounds$")
    frame = list_below(app, "AXButton", "Up")
    before = clips(app)
    app.double_click(*row_point(frame, 0, 22))
    app.wait(lambda: len(clips(app)) == len(before) + 1, "a-tone imported from the Files tab", 20)
    tab = press_tab(app, "Project Media")
    # The rows are painted (not in the AX tree): the list is found below the tab, its first row is
    # the only source.
    frame = app.wait(lambda: list_below_frame(tab["frame"], app.ax(), False), "the media list", 10)
    placed = clips(app)
    app.double_click(*row_point(frame, 0, 26))
    app.wait(lambda: len(clips(app)) == len(placed) + 1, f"the source placed as a clip again ({len(placed)} clips)", 20)


@test(project=with_sounds, covers=["Browser"])
def a_file_chosen_in_the_files_tab_shows_its_waveform_in_the_audition_bar_at_once(app):
    """One click on a file in the Files tab: the audition bar names it and draws its waveform
    before anything plays (the person's ask). The waveform is painted; the check is its name."""
    show_panel(app, "Browser", "browser")
    text_matching(app, r"sounds$")
    frame = list_below(app, "AXButton", "Up")
    app.click(*row_point(frame, 1, 22))
    text_matching(app, r"^b-tone")


@test(project=with_sounds, covers=["Browser"])
def a_project_media_row_chosen_shows_its_waveform_in_the_audition_bar_at_once(app):
    """A source imported, then one click on its Project Media row: the audition bar names it at
    once, its waveform drawn from the stored summary, before anything is played (the person's ask:
    not only once it plays). The waveform itself is painted; the probe-free check is its name."""
    show_panel(app, "Browser", "browser")
    text_matching(app, r"sounds$")
    frame = list_below(app, "AXButton", "Up")
    before = clips(app)
    app.double_click(*row_point(frame, 0, 22))
    app.wait(lambda: len(clips(app)) == len(before) + 1, "a-tone imported from the Files tab", 20)
    tab = press_tab(app, "Project Media")
    frame = app.wait(lambda: list_below_frame(tab["frame"], app.ax(), False), "the media list", 10)
    app.click(*row_point(frame, 0, 26))
    text_matching(app, r"^a-tone")


@test(project=PLAIN, covers=["Preset browser", "Browser"])
def the_presets_tab_finds_a_preset_by_name_and_a_double_click_uses_it(app):
    """The Browser's Presets tab lists every device's presets; Gentle Glue typed in the search
    finds it, and a double click puts it on the selected track; Clear filters lists them all again.
    (View > Browse Presets opens the tab directly too: view_browse_presets_shows_the_browsers_presets_tab
    in shell.py.)"""
    select_track(app, "Tone A")
    show_panel(app, "Browser", "browser")
    press_tab(app, "Presets")
    every = text_matching(app, r"^\d+ presets?")
    assert int(every.split()[0]) > 100, f"every device's presets: {every!r}"
    tree = app.ax()
    # Devices / Chains / Tracks are toggles (AXCheckBox).
    kinds = app.find("AXCheckBox", "Devices", tree=tree)
    clear = app.find("AXButton", "Clear filters", tree=tree)
    fields = [e for e in tree if e["role"] == "AXTextField" and e["frame"]
              and kinds["frame"][1] < e["frame"][1] < clear["frame"][1]]
    if not fields:
        raise Failure(f"no search field between Devices {kinds['frame']} and Clear filters {clear['frame']}")
    app.click(*centre(fields[0]["frame"]))
    app.type("Gentle Glue")
    found = text_matching(app, r"^1 preset\b")
    frame = list_below(app, "AXButton", "Clear filters")
    # Row 0 is its device's header, row 1 the preset.
    app.double_click(*row_point(frame, 1, 22))
    app.wait(lambda: any(app.props(d).get("presetName") == "Gentle Glue" for d in chain_of(app, "Tone A")),
             f"Gentle Glue on Tone A (the search said {found!r})", 10)
    app.button("Clear filters")
    again = text_matching(app, r"^\d+ presets?")
    assert again.split()[0] == every.split()[0], f"all again: {again!r} vs {every!r}"


def preset_delete_fixture(folder):
    """Seed only the test process's isolated preset root before discovery runs at startup."""
    root = os.path.join(folder, "user-presets")
    for device, name in (("gain", "GUI browser delete regression"),
                         ("compressor", "GUI browser deletion sentinel")):
        directory = os.path.join(root, device)
        os.makedirs(directory, exist_ok=True)
        with open(os.path.join(directory, name + ".json"), "w", encoding="utf-8") as f:
            json.dump({"presets": [{"name": name, "params": {"gain": 0.0}}]}, f)
    return None


@test(project=preset_delete_fixture, covers=["Presets out of the code"])
def the_browser_deletes_the_exact_user_preset_without_a_track_device(app):
    """Delete Gain's filtered row, cancel first, with no device anywhere in the project."""
    assert not app.boxes("Device"), "the regression requires no device on any track"
    app.menu("View", "Browse Presets")
    tree = app.ax()
    kinds = app.find("AXCheckBox", "Devices", tree=tree)
    clear = app.find("AXButton", "Clear filters", tree=tree)
    fields = [e for e in tree if e["role"] == "AXTextField" and e["frame"]
              and kinds["frame"][1] < e["frame"][1] < clear["frame"][1]]
    assert fields, "the Presets search field"
    app.click(*centre(fields[0]["frame"]))
    app.type("GUI browser delete regression")
    text_matching(app, r"^1 preset\b")
    before, state = app.graph(), app.state()
    preset = os.path.join(app.workdir, "user-presets", "gain", "GUI browser delete regression.json")
    sentinel = os.path.join(app.workdir, "user-presets", "compressor", "GUI browser deletion sentinel.json")
    frame = list_below(app, "AXButton", "Clear filters")
    # Search returns exactly one preset: row 0 is Gain's heading, row 1 its user preset.
    app.context_menu(*row_point(frame, 1, 22), "Delete")
    app.answer_alert("Cancel")
    assert os.path.isfile(preset), "Cancel keeps the preset"
    text_matching(app, r"^1 preset\b")
    app.context_menu(*row_point(frame, 1, 22), "Delete")
    app.answer_alert("Delete")
    app.wait(lambda: not os.path.exists(preset), "Gain's user preset removed")
    text_matching(app, r"^0 presets\b")
    assert os.path.isfile(sentinel), "another device's preset survives"
    assert app.graph() == before, "deleting a library preset leaves the project unchanged"
    after = app.state()
    for key in ("dirty", "can_undo", "can_redo"):
        assert after[key] == state[key], (key, state[key], after[key])


@test(covers=["Preset metadata"])
def the_save_chain_dialog_offers_the_tag_groups_with_no_device_in_the_project(app):
    """The tag vocabulary is the device libraries' own, not a running device's: on an empty
    project, Preset > Save Chain... opens a dialog tall enough for the three tag groups' chips
    (the dialog grows 30 px per group over its 260 px base). Written, not run."""
    assert not app.boxes("Device"), "the regression requires no device on any track"
    tracks = app.state()["tracks"]
    app.key("cmd+t")
    new = app.wait(lambda: [t for t in app.state()["tracks"] if t not in tracks], "a new track")[0]
    name = app.props(new)["name"]
    select_track(app, name)
    app.menu("View", "FX")
    app.wait_for("AXStaticText", value=f"FX  -  {name}", timeout=10.0)
    app.button("Preset")
    app.pick("Save Chain\u2026")
    dialog = app.wait(lambda: next((e for e in app.ax() if e["role"] == "AXWindow" and e["name"] == "Save Chain"
                                    and e["frame"]), None), "the Save Chain window", 10)
    height = dialog["frame"][3]
    assert height >= 260 + 3 * 30, f"room for the three tag groups' chips: the window is {height} px tall"
    app.button("Cancel")


# --- the Inspector --------------------------------------------------------------------------------

def name_field(app, value):
    return app.wait(lambda: next((e for e in app.ax() if e["role"] == "AXTextField" and e["value"] == value), None),
                    f"the Inspector's field reading {value!r}", 10)


@test(project=PLAIN, covers=["Inspector"])
def the_inspector_renames_the_selected_track_in_one_undo_step(app):
    """View > Inspector; a track selected shows its name; typed over, the track is renamed."""
    show_panel(app, "Inspector", "inspector")
    t = select_track(app, "Tone A")
    field = name_field(app, "Tone A")
    app.click(*centre(field["frame"]))
    app.key("cmd+a")
    app.type("Lead")
    app.key("return")
    app.wait(lambda: app.props(t).get("name") == "Lead", "renamed Lead")
    undo(app)
    app.wait(lambda: app.props(t).get("name") == "Tone A", "one undo step")


@test(project=PLAIN, covers=["Inspector"])
def the_inspectors_mute_and_typed_gain_reach_the_track(app):
    """The Inspector's Mute mutes the selected track; -12 typed into its gain read-out sets -12 dB."""
    show_panel(app, "Inspector", "inspector")
    t = select_track(app, "Tone B")
    name_field(app, "Tone B")
    # Mute latches: a toggle (AXCheckBox), not a push button.
    app.press("AXCheckBox", "Mute")
    app.wait(lambda: app.props(t).get("muted") is True, "muted from the Inspector")
    def readout():
        # The field on the Gain slider's row, right of it (it reads "-6.0", no unit).
        tree = app.ax()
        slider = app.find("AXSlider", "Gain", tree=tree)
        return slider and next((e for e in tree if e["role"] == "AXTextField" and e["frame"]
                                and abs(centre(e["frame"])[1] - centre(slider["frame"])[1]) < 6
                                and e["frame"][0] > slider["frame"][0]), None)
    gain = app.wait(readout, "the gain read-out beside the Gain slider", 10)
    app.click(*centre(gain["frame"]))
    app.key("cmd+a")
    app.type("-12")
    app.key("return")
    want = 10 ** (-12 / 20)
    app.wait(lambda: abs(app.props(t).get("gain", 1.0) - want) < 0.005,
             f"-12 dB typed: gain {want:.4f} (read-out was {gain['value']!r}, gain now {app.props(t).get('gain')})")


# --- the scan, and hosted plug-ins ----------------------------------------------------------------

def need_plugins():
    if not any(os.path.isdir(d) and os.listdir(d) for d in PLUGIN_DIRS):
        raise Skip(f"no plug-ins installed in {PLUGIN_DIRS}")


def scan_children(pid):
    """The app's child processes loading one plug-in file each (`zonus --one <file>`)."""
    out = subprocess.run(["ps", "-A", "-o", "pid=,ppid=,command="], capture_output=True, text=True).stdout
    found = set()
    for line in out.splitlines():
        parts = line.split(None, 2)
        if len(parts) == 3 and parts[1] == str(pid) and " --one" in f" {parts[2]}":
            found.add(parts[2][:160])
    return found


def wait_for_cache(app, watch=None):
    """The start-up scan's cache in the test's settings folder, once the scan wrote it; the children
    seen meanwhile go into watch."""
    cache = os.path.join(app.settings_dir, "plugin-scan.json")
    end = time.monotonic() + SCAN_TIMEOUT
    while not os.path.isfile(cache):
        if watch is not None:
            watch |= scan_children(app.pid)
        if not app.alive():
            raise Failure(f"the app died during the scan; log tail:\n{app.log()[-2000:]}")
        if time.monotonic() > end:
            raise Failure(f"no scan cache after {SCAN_TIMEOUT} s")
        time.sleep(0.1)
    time.sleep(0.5)  # the app adopts the list on its next poll
    with open(cache, encoding="utf-8") as f:
        return json.load(f).get("entries", [])


@test(slow=True, covers=["Plugin **scan**", "Out-of-process scanning"])
def the_start_up_scan_loads_each_file_in_a_child_and_keeps_its_list(app):
    """A first start scans the installed plug-ins, each file loaded in a child process of the app,
    and writes the list to the settings folder; the app is still up."""
    need_plugins()
    children = set()
    entries = wait_for_cache(app, children)
    found = [p["name"] for e in entries for p in e.get("plugins", [])]
    assert entries and found, f"plug-ins listed: {len(entries)} files, {found[:5]}"
    assert children, "a scan child (`zonus --one <file>`) was seen while it ran"
    assert app.alive(), "the app survived its scan"


@test(slow=True, covers=["Plugin **scan**"])
def scan_for_plug_ins_rescans_and_says_how_many_it_knows(app):
    """Plug-in > Scan for Plug-ins... says it is scanning, then how many plug-ins it knows."""
    need_plugins()
    wait_for_cache(app)
    app.menu("Plug-in", "Scan for Plug-ins...")
    text_matching(app, r"^Scanning for plug-ins")
    said = text_matching(app, r"^\d+ plug-in\(s\) known after scanning", SCAN_TIMEOUT)
    assert int(said.split()[0]) > 0, said


def scanned(entries, ext):
    """(name, instrument) of every plug-in in files ending ext, the effects first."""
    out = [(p["name"], "instrument" in p.get("features", []))
           for e in entries if not e.get("failure") and str(e["path"]).lower().endswith(ext)
           for p in e.get("plugins", [])]
    return sorted(out, key=lambda n: n[1])


def add_hosted(app, track, name, fmt):
    """Plug-in > Third-party > "<name> (<fmt>)" on the selected track: the device made (its window,
    not a stand-in's notice) and its id."""
    select_track(app, track)
    before = set(chain_of(app, track))
    n = ax_windows(app)
    plugin_menu(app, "Third-party", f"{name} ({fmt})")
    window_or_alert(app, n + 1, 30)
    new = app.wait(lambda: [d for d in chain_of(app, track) if d not in before], f"{name} on {track}", 20)
    p = app.props(new[0])
    assert (p.get("pluginId") or "").startswith(f"{fmt}-{name}-"), f"the hosted plug-in's box: {p}"
    wait_window(app, new[0], 20)
    return new[0]


@test(project=PLAIN, slow=True, covers=["CLAP hosting adapter *(0.9)*", "Add + edit plugins from the UI"])
def a_scanned_clap_plug_in_is_added_from_the_menu_and_opens(app):
    """A CLAP plug-in the scan found, chosen under Plug-in > Third-party, goes on the selected track
    and opens in its window."""
    need_plugins()
    found = scanned(wait_for_cache(app), ".clap")
    if not found:
        raise Skip("no CLAP plug-in scanned on this Mac")
    name, _instrument = found[0]
    add_hosted(app, "Tone A", name, "CLAP")


@test(project=PLAIN, slow=True, covers=["VST3 + LV2 hosting; CLAP extension seam documented",
                                        "Add + edit plugins from the UI"])
def a_scanned_vst3_plug_in_is_added_from_the_menu_and_opens(app):
    """A VST3 plug-in the scan found (an effect when there is one), chosen under Plug-in >
    Third-party, goes on the selected track and opens in its window."""
    need_plugins()
    found = scanned(wait_for_cache(app), ".vst3")
    if not found:
        raise Skip("no VST3 plug-in scanned on this Mac")
    name, _instrument = found[0]
    add_hosted(app, "Tone A", name, "VST3")
