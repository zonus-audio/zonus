"""MIDI: clips made from the lanes' and the tracks' menus, moved, faded and levelled from their own
menu, the MIDI panels, Fill with Click, MIDI saved as files, the instrument menu and Settings > MIDI
Control (no hardware: what a person does on the page, and the file it writes)."""

import json
import os
from pathlib import Path

from harness import Failure, centre, corpus_copy, test, until

PLAIN = "audio-plain.zproj"
SYNTH = "midi-instrument.zproj"
PPQN = 960
ADD_HERE = "Add MIDI Clip Here"  # the empty lane's item; its label goes on with the ⌘ hint


# --- helpers ---------------------------------------------------------------------------------



def midi_boxes(app):
    return {b["id"]: b.get("props", {}) for b in app.boxes("MidiClip")}


def midi_clips_on_screen(app):
    return [c for c in app.clips() if c["kind"] == "Midi"]


def owner_track(app, clip_id):
    """The name of the track whose midiClips hold clip_id, or None."""
    for t in app.boxes("Track"):
        if clip_id in (t.get("props", {}).get("midiClips") or []):
            return t["props"].get("name")
    return None


def new_midi_clip(app, before):
    """The one MidiClip box that is not in before (a dict of id -> props), waited for."""
    def added():
        now = midi_boxes(app)
        fresh = [i for i in now if i not in before]
        return fresh[0] if len(fresh) == 1 else None
    return app.wait(added, f"one new MidiClip box (had {len(before)})")








def clear_body(app, c):
    """A point low in clip c that no other clip covers: a clip added at the playhead lies under
    the audio clip already there, which takes the pointer."""
    others = [o["rect"] for o in app.clips() if o["id"] != c["id"]]
    x, y, w, h = c["rect"]
    for fx in (0.1, 0.3, 0.5, 0.7, 0.9):
        px, py = x + w * fx, y + h * 0.6
        if not any(ox <= px <= ox + ow and oy <= py <= oy + oh for ox, oy, ow, oh in others):
            return px, py
    raise Failure(f"no point of clip {c['rect']} clear of the others {others}")


def clip_body(c):
    """Low in a MIDI clip and left of its loop switch, as a person grabs one."""
    x, y, w, h = c["rect"]
    return x + min(20.0, w * 0.3), y + h * 0.6


def seconds_per_px(app, clip_name, length_sec):
    """The timeline's scale and origin, measured off a clip whose start and length are known."""
    x, _, w, _ = app.clip(clip_name)["rect"]
    return x, length_sec / w


def the_synth_clip(app):
    clips = midi_clips_on_screen(app)
    assert len(clips) == 1, f"one MIDI clip on screen in midi-instrument: {clips}"
    return clips[0]


# --- M-3 MIDI clips --------------------------------------------------------------------------

@test(project=SYNTH, covers=["M-3 MIDI clips"])
def the_projects_midi_clip_is_drawn_on_its_track(app):
    """midi-instrument's clip is drawn as a MIDI clip inside the Synth track's lane."""
    c = the_synth_clip(app)
    lane = app.track("Synth")["lane"]
    x, y, w, h = c["rect"]
    assert lane[1] - 1 <= y and y + h <= lane[1] + lane[3] + 1, f"inside Synth's lane: {c['rect']} {lane}"
    props = app.props(c["id"])
    assert len(props.get("notes", [])) == 8, f"its eight notes: {props.get('notes')}"
    assert owner_track(app, c["id"]) == "Synth", owner_track(app, c["id"])
    ppb = app.state()["view"]["pixels_per_beat"]
    beats = props["windowLengthTick"] / PPQN
    assert abs(w - beats * ppb) <= 2, f"{beats} beats wide at {ppb} px a beat, drawn {w} px"


@test(project=PLAIN, covers=["M-3 MIDI clips", "MIDI editor"])
def an_empty_lanes_menu_adds_a_midi_clip_where_it_was_clicked(app):
    """A right-click on an empty stretch of Tone A, Add MIDI Clip Here: four bars there, selected,
    and the MIDI editor shown."""
    app.snap_off()
    x0, spp = seconds_per_px(app, "A1", 1.0)
    lane = app.track("Tone A")["lane"]
    at = (x0 + 3.5 / spp, lane[1] + lane[3] * 0.5)  # past A2, which ends at 2.5 s
    before = midi_boxes(app)
    app.right_click(*at)
    app.pick(lambda n: n.startswith(ADD_HERE), ADD_HERE)
    clip = new_midi_clip(app, before)
    props = app.props(clip)
    tempo = app.transport()["tempo"]
    want = (at[0] - x0) * spp * tempo / 60 * PPQN
    assert abs(props["timelineTick"] - want) <= PPQN / 8, f"at tick {props['timelineTick']}, clicked at {want:.0f}"
    assert props["windowLengthTick"] == 16 * PPQN, f"four bars: {props['windowLengthTick']}"
    assert props.get("notes", []) == [], props.get("notes")
    assert owner_track(app, clip) == "Tone A", owner_track(app, clip)
    app.wait(lambda: app.state()["view"]["selected_clips"] == [clip], "the new clip selected")
    app.wait(lambda: "pianoroll" in app.state()["shown"], "the MIDI editor shown")


@test(project=PLAIN, covers=["M-3 MIDI clips"])
def a_tracks_header_menu_adds_a_midi_clip_at_the_playhead(app):
    """Tone B's header menu, Add MIDI Clip: a clip on Tone B where the playhead is."""
    before = midi_boxes(app)
    pos = app.transport()["position"]
    app.context_menu(*app.header_point("Tone B"), "Add MIDI Clip")
    clip = new_midi_clip(app, before)
    props = app.props(clip)
    want = pos * app.transport()["tempo"] / 60 * PPQN
    assert abs(props["timelineTick"] - want) <= 1, f"at tick {props['timelineTick']}, the playhead at {want:.0f}"
    assert owner_track(app, clip) == "Tone B", owner_track(app, clip)
    app.wait(lambda: any(c["id"] == clip for c in midi_clips_on_screen(app)), "drawn on screen")


@test(project=PLAIN, covers=["M-3 MIDI clips", "Commands, shortcuts & menus"])
def track_menu_add_midi_clip_is_one_undo_step(app):
    """Track > Add MIDI Clip on the selected track adds a clip; ⌘Z takes it away again."""
    app.click(*app.header_point("Muted"))
    muted = app.track_box("Muted")["id"]
    app.wait(lambda: app.state()["view"]["selected_tracks"] == [muted], "Muted selected")
    before = midi_boxes(app)
    app.menu("Track", "Add MIDI Clip")
    clip = new_midi_clip(app, before)
    assert owner_track(app, clip) == "Muted", owner_track(app, clip)
    app.key("cmd+z")
    app.wait(lambda: clip not in midi_boxes(app), "undo removed the clip")
    assert clip not in (app.track_box("Muted")["props"].get("midiClips") or []), "and its track forgot it"


@test(project=SYNTH, covers=["M-3 MIDI clips", "Move & trim"])
def a_midi_clip_dragged_moves_by_ticks_and_one_undo_takes_it_back(app):
    """The Synth clip dragged 80 px later starts that many beats later, in ticks; ⌘Z puts it back."""
    app.snap_off()
    c = the_synth_clip(app)
    before = app.props(c["id"])["timelineTick"]
    x, y, w, h = c["rect"]
    a = (x + w * 0.5, y + h * 0.85)
    app.drag(a, (a[0] + 80, a[1]))
    after = app.wait(lambda: (lambda t: t if t > before else None)(app.props(c["id"])["timelineTick"]),
                     "the clip moved later")
    want = 80 / app.state()["view"]["pixels_per_beat"] * PPQN
    assert abs((after - before) - want) <= PPQN / 8, f"moved {after - before} ticks, expected {want:.0f}"
    notes = app.props(c["id"])["notes"]
    assert notes[0]["t"] == 0, f"the notes move with the clip, not inside it: {notes[0]}"
    app.key("cmd+z")
    app.wait(lambda: app.props(c["id"])["timelineTick"] == before, "undo put it back")


@test(project=SYNTH, covers=["M-3 MIDI clips"])
def a_midi_clips_own_menu_fades_and_levels_it(app):
    """The clip's menu: Fade In > 1/4 is a quarter of its own length; Level > +6 dB doubles it."""
    c = the_synth_clip(app)
    own = app.props(c["id"])
    app.context_menu(*clip_body(c), "Fade In", "1/4")
    app.wait(lambda: app.props(c["id"]).get("fadeInTicks") == own["windowLengthTick"] // 4,
             f"fade in of {own['windowLengthTick'] // 4} ticks")
    assert app.props(c["id"]).get("fadeOutTicks", 0) == 0, app.props(c["id"]).get("fadeOutTicks")
    app.context_menu(*clip_body(c), "Level", "+6 dB")
    want = own["gain"] * 10 ** (6 / 20)
    app.wait(lambda: abs(app.props(c["id"])["gain"] - want) < 1e-3, f"gain {want:.4f}")
    app.context_menu(*clip_body(c), "Remove Fades")
    app.wait(lambda: app.props(c["id"]).get("fadeInTicks") == 0, "fades removed")


# --- MIDI editor ------------------------------------------------------------------------------

@test(project=SYNTH, covers=["MIDI editor", "Panels"])
def the_view_menu_shows_and_hides_the_midi_panels(app):
    """View > MIDI Editor, MIDI Events and MIDI Keyboard each bring their panel and take it away."""
    for item, panel in (("MIDI Editor", "pianoroll"), ("MIDI Events", "eventlist"), ("MIDI Keyboard", "midikeyboard")):
        was = panel in app.state()["shown"]
        app.menu("View", item)
        app.wait(lambda: (panel in app.state()["shown"]) != was, f"View > {item} toggled {panel} (was {was})")
        app.menu("View", item)
        app.wait(lambda: (panel in app.state()["shown"]) == was, f"View > {item} again put {panel} back")


@test(project=SYNTH, covers=["MIDI editor"])
def the_event_list_adds_a_cc_to_the_selected_clip_in_one_undo_step(app):
    """The Synth clip selected and View > MIDI Events shown: the list holds its eight notes, Add
    makes a CC event in the clip (the type the list offers first), and ⌘Z takes it away."""
    c = the_synth_clip(app)
    app.click(*clip_body(c))
    app.wait(lambda: app.state()["view"]["selected_clips"] == [c["id"]], "the Synth clip selected")
    if "eventlist" not in app.state()["shown"]:
        app.menu("View", "MIDI Events")
    app.wait(lambda: "eventlist" in app.state()["shown"], "the event list shown")
    app.wait_for("AXStaticText", value="8 notes")
    before = len(app.props(c["id"]).get("events") or [])
    app.button("Add")
    app.wait(lambda: len(app.props(c["id"]).get("events") or []) == before + 1, "Add made one event")
    added = (app.props(c["id"]).get("events") or [])[-1]
    assert added.get("type") == "cc", f"a CC: {added}"
    app.key("cmd+z")
    app.wait(lambda: len(app.props(c["id"]).get("events") or []) == before, "undo took it away")


# --- Fill with Click (the metronome's click as MIDI) ------------------------------------------

def an_empty_clip_on(app, track):
    before = midi_boxes(app)
    app.context_menu(*app.header_point(track), "Add MIDI Clip")
    return new_midi_clip(app, before)


@test(project=PLAIN, covers=["Metronome", "M-3 MIDI clips"])
def fill_with_click_from_a_clips_menu_writes_a_note_per_beat(app):
    """An empty four-bar clip, its menu's Fill with Click, Fill: sixteen notes, one undo step."""
    clip = an_empty_clip_on(app, "Tone B")
    c = app.wait(lambda: next((x for x in midi_clips_on_screen(app) if x["id"] == clip), None), "the clip drawn")
    app.context_menu(*clear_body(app, c), "Fill with Click")
    app.wait_for("AXButton", "Fill")
    app.button("Fill")
    app.gone("AXButton", "Fill")
    notes = app.wait(lambda: app.props(clip).get("notes"), "notes written")
    assert len(notes) == 16, f"a note a beat over four bars of 4/4: {len(notes)} notes {notes[:4]}..."
    starts = sorted(n["t"] for n in notes)
    assert starts == [i * PPQN for i in range(16)], f"on the beats: {starts}"
    app.key("cmd+z")
    app.wait(lambda: not app.props(clip).get("notes"), "one undo emptied it")


@test(project=PLAIN, covers=["Metronome"])
def fill_with_click_from_the_edit_menu_needs_a_midi_clip(app):
    """Edit > Clip > Fill with Click with no MIDI clip selected opens nothing and says why."""
    assert not app.state()["view"]["selected_clips"], app.state()["view"]["selected_clips"]
    app.menu("Edit", "Clip", "Fill with Click")
    text = app.wait(lambda: next((e["value"] for e in app.ax() if e["role"] == "AXStaticText"
                                  and (e["value"] or "").startswith("Select a MIDI clip")), None),
                    "the status says to select a MIDI clip")
    assert not app.find("AXButton", "Fill"), f"no dialog; status {text!r}"


@test(project=PLAIN, covers=["Metronome", "M-3 MIDI clips"])
def fill_with_click_from_the_edit_menu_fills_the_selected_clip(app):
    """A new clip (selected as it is made), Edit > Clip > Fill with Click, Fill: the click written."""
    clip = an_empty_clip_on(app, "Tone A")
    app.wait(lambda: app.state()["view"]["selected_clips"] == [clip], "the new clip selected")
    app.menu("Edit", "Clip", "Fill with Click")
    app.wait_for("AXButton", "Fill")
    app.button("Fill")
    app.wait(lambda: len(app.props(clip).get("notes", [])) == 16,
             "sixteen click notes in the selected clip")


# --- MIDI files ---------------------------------------------------------------------------------

def assert_smf(path):
    with open(path, "rb") as f:
        data = f.read()
    assert data[:4] == b"MThd" and b"MTrk" in data, f"{path}: not a Standard MIDI File ({data[:16]!r})"
    assert len(data) > 40, f"{path}: {len(data)} bytes, no notes in it"


@test(project=SYNTH, covers=["MIDI files — import and save"])
def save_as_midi_file_from_a_clips_menu_writes_a_standard_midi_file(app):
    """The clip's menu, Save as MIDI File..., a path in the save panel: a .mid is written there."""
    c = the_synth_clip(app)
    target = os.path.join(app.workdir, "out", "riff.mid")
    os.makedirs(os.path.dirname(target), exist_ok=True)
    app.context_menu(*clip_body(c), "Save as MIDI File...")
    app.choose_path(target)
    if not until(lambda: os.path.isfile(target), 6):
        raise Failure(f"no {target}: {os.listdir(os.path.dirname(target))}")
    assert_smf(target)


@test(project=SYNTH, covers=["MIDI files — import and save"])
def save_track_as_midi_file_from_its_header_menu(app):
    """Synth's header menu, Save Track as MIDI File...: the track's notes in one .mid."""
    target = os.path.join(app.workdir, "out", "synth.mid")
    os.makedirs(os.path.dirname(target), exist_ok=True)
    app.context_menu(*app.header_point("Synth"), "Save Track as MIDI File...")
    app.choose_path(target)
    if not until(lambda: os.path.isfile(target), 6):
        raise Failure(f"no {target}: {os.listdir(os.path.dirname(target))}")
    assert_smf(target)


@test(project=PLAIN, covers=["MIDI files — import and save"])
def export_midi_file_without_midi_says_there_is_nothing_to_save(app):
    """File > Export MIDI File... on a project of audio only: an alert, and no save panel."""
    app.menu("File", "Export MIDI File...")
    # An alert is up: the probe must not be asked until it is gone (rs/gui-tests/README.md).
    texts = until(lambda: [e["value"] or e["name"] for e in app.ax()
                           if e["role"] == "AXStaticText" and "Nothing to save" in (e["value"] or e["name"] or "")], 6, 0.25)
    assert texts, "an alert saying there is nothing to save"
    assert not app.find("AXTextField", "Save As:"), "no save panel"
    app.answer_alert("OK")
    if not until(lambda: not app.find("AXButton", "OK"), 6, 0.25):
        raise Failure("the alert stayed up")
    app.wait(lambda: not app.state()["dirty"], "the project untouched")


# --- instruments ----------------------------------------------------------------------------------

@test(covers=["Instrument hosting"])
def the_track_menu_says_why_no_instrument_can_be_inserted(app):
    """With no plug-ins scanned (a fresh settings folder), Track offers Insert Virtual Instrument on
    New Track greyed, with the reason in its name."""
    app.press("AXMenuItem", "Track")
    app.wait(lambda: app.menu_items(), "the Track menu open")
    items = [e for e in app.open_menu_elements() if e["role"].startswith("AXMenuItem")
             and (e["name"] or "").startswith("Insert Virtual Instrument on New Track")]
    app.key("escape")
    assert items, f"the instrument item in Track: {app.menu_items()}"
    e = items[0]
    assert "no instruments scanned" in e["name"], e["name"]
    assert e["enabled"] is False, f"greyed: {e}"


# --- MIDI control surface (Settings > MIDI Control) ------------------------------------------------

def surface_file(app):
    return os.path.join(app.settings_dir, "midicontrol.json")


def surface_library(app):
    try:
        with open(surface_file(app), encoding="utf-8") as f:
            return json.load(f)
    except (OSError, ValueError):
        return None


def active_mappings(app):
    lib = surface_library(app)
    if not lib:
        return None
    return lib["configurations"][lib.get("active", 0)].get("mappings", [])


def open_midi_control(app):
    """File > Settings..., then its MIDI Control tab; the page's Learn button, once it is shown."""
    app.menu("File", "Settings...")

    def tab():
        return next((e for e in app.ax() if e["name"] == "MIDI Control" and e["frame"]
                     and not e["role"].startswith("AXMenu")), None)
    t = until(tab, 8, 0.3)
    if not t:
        raise Failure("no MIDI Control tab in the Settings window")
    app.click(*centre(t["frame"]))
    return app.wait(lambda: next((e for e in app.ax() if e["role"] == "AXButton" and e["name"] == "Learn"
                                  and e["frame"] and e["frame"][2] > 0), None), "the MIDI Control page shown")


def button_beside(app, name, row):
    """The button called name on the same row as element row (other pages have their own Add)."""
    cy = row["frame"][1] + row["frame"][3] / 2
    hits = [e for e in app.ax() if e["role"] == "AXButton" and e["name"] == name and e["frame"]
            and abs(e["frame"][1] + e["frame"][3] / 2 - cy) < 4]
    if not hits:
        raise Failure(f"no {name} button beside {row['name']} at y {cy}")
    return hits[0]


@test(covers=["MIDI control surface", "Settings window"])
def midi_control_add_listens_and_remove_takes_the_mapping_away(app):
    """Add makes a mapping and listens for a control; Remove deletes it; both saved at once."""
    learn = open_midi_control(app)
    app.click(*centre(button_beside(app, "Add", learn)["frame"]))
    app.wait(lambda: active_mappings(app) is not None and len(active_mappings(app)) == 1,
             f"one mapping in {surface_file(app)}")
    m = active_mappings(app)[0]
    assert m["target"] == "command", f"a new mapping runs a command until told otherwise: {m}"
    app.wait_for("AXButton", "Listening…")
    remove = button_beside(app, "Remove", learn)
    assert remove["enabled"], f"Remove offered for the selected row: {remove}"
    app.click(*centre(remove["frame"]))
    app.wait(lambda: active_mappings(app) == [], f"no mapping left in {surface_file(app)}")


@test(covers=["MIDI control surface"])
def midi_control_learn_toggles_listening(app):
    """Learn starts listening for the next control moved; pressed again, it stops."""
    learn = open_midi_control(app)
    app.click(*centre(learn["frame"]))
    listening = app.wait_for("AXButton", "Listening…")
    app.click(*centre(listening["frame"]))
    app.wait_for("AXButton", "Learn")
    assert not app.find("AXButton", "Listening…"), "listening stopped"


@test(covers=["MIDI control surface"])
def midi_control_a_new_configuration_is_named_and_saved(app):
    """The configuration menu's New Configuration, a name typed over the picker: a second
    configuration, active, in the saved library."""
    open_midi_control(app)
    more = app.wait(lambda: next((e for e in app.ax() if e["role"] == "AXButton" and e["name"] == "..."
                                  and e["frame"] and e["frame"][2] > 0), None), "the configuration's ... button")
    app.click(*centre(more["frame"]))
    item = app.wait(lambda: app.find_menu_item("New Configuration"), "the configuration menu")
    app.click(*centre(item["frame"]))
    app.key("cmd+a")
    app.type("Desk B")
    app.key("return")
    lib = app.wait(lambda: (lambda l: l if l and len(l["configurations"]) == 2 else None)(surface_library(app)),
                   f"two configurations in {surface_file(app)}")
    names = [c["name"] for c in lib["configurations"]]
    assert "Desk B" in names, names
    assert names[lib["active"]] == "Desk B", f"the new one active: {lib['active']} of {names}"


# --- the Velocity slider's colour (C++ PianoRollPanel::tintVelocitySlider) ---------------------

def png_rgb(path, x, y):
    """The RGB at (x, y) of an 8-bit PNG, read with the standard library alone: the screenshot is
    taken at the window's pixels, and the test asks what colour one of them is."""
    import struct
    import zlib

    with open(path, "rb") as f:
        data = f.read()
    pos, idat, w, depth, ctype = 8, [], 0, 8, 6
    while pos < len(data):
        n, kind = struct.unpack(">I4s", data[pos:pos + 8])
        body = data[pos + 8:pos + 8 + n]
        if kind == b"IHDR":
            w, h, depth, ctype = struct.unpack(">IIBB", body[:10])
        elif kind == b"IDAT":
            idat.append(body)
        pos += 12 + n
    if depth != 8 or ctype not in (2, 6):
        raise Failure(f"a PNG of depth {depth}, colour type {ctype}: not read")
    bpp = 3 if ctype == 2 else 4
    raw = zlib.decompress(b"".join(idat))
    stride = w * bpp
    prev = bytearray(stride)
    i = 0
    for row in range(h):
        kind = raw[i]
        line = bytearray(raw[i + 1:i + 1 + stride])
        i += 1 + stride
        for k in range(stride):
            a = line[k - bpp] if k >= bpp else 0
            b = prev[k]
            c = prev[k - bpp] if k >= bpp else 0
            if kind == 1:
                pred = a
            elif kind == 2:
                pred = b
            elif kind == 3:
                pred = (a + b) // 2
            elif kind == 4:
                p = a + b - c
                pa, pb, pc = abs(p - a), abs(p - b), abs(p - c)
                pred = a if pa <= pb and pa <= pc else (b if pb <= pc else c)
            else:
                pred = 0
            line[k] = (line[k] + pred) & 255
        if row == y:
            return tuple(line[x * bpp:x * bpp + 3])
        prev = line
    raise Failure(f"the PNG has {h} rows, not row {y}")


@test(project=SYNTH, covers=["MIDI editor"])
def the_velocity_slider_is_tinted_by_the_new_notes_velocity(app):
    """The MIDI editor on the Synth clip: the Velocity slider drawn green at about 40 %, its fill
    the velocity's colour (the thumb's hue, not the theme's), and red-orange at about 90 %. The
    colour is read from the window's screenshot, in the fill's middle-left, where both values
    leave it painted."""
    import tempfile

    c = the_synth_clip(app)
    app.click(*clip_body(c))
    app.wait(lambda: app.state()["view"]["selected_clips"] == [c["id"]], "the Synth clip selected")
    if "pianoroll" not in app.state()["shown"]:
        app.menu("View", "MIDI Editor")
    app.wait(lambda: "pianoroll" in app.state()["shown"], "the MIDI editor shown")
    slider = app.wait_for("AXSlider", "Velocity")
    x, y, w, h = slider["frame"]
    import struct

    shots = tempfile.mkdtemp(prefix="velslider")
    sampled = {}
    grabbed = 0.79  # the default 100 is about 79 % of the width; each drag leaves the thumb at `at`
    for label, at in (("about 40 %", 0.40), ("about 90 %", 0.90)):
        app.drag((x + w * grabbed, y + h / 2), (x + w * at, y + h / 2), steps=12)
        grabbed = at
        window = next(win for win in app.state()["windows"]
                      if win["rect"][0] <= x < win["rect"][0] + win["rect"][2]
                      and win["rect"][1] <= y < win["rect"][1] + win["rect"][3])
        path = os.path.join(shots, f"{at:.2f}.png")
        app.screenshot(path)
        # The screenshot's pixels per point, from the window's size in points.
        with open(path, "rb") as f:
            png_w = struct.unpack(">I", f.read(24)[16:20])[0]
        scale = png_w / window["rect"][2]
        px = round((x + w * 0.20 - window["rect"][0]) * scale)
        py = round((y + h / 2 - window["rect"][1]) * scale)
        sampled[label] = png_rgb(path, px, py)
        print(f"velocity {label}: fill pixel {sampled[label]} at ({px}, {py}), scale {scale:.2f}")
    low, high = sampled["about 40 %"], sampled["about 90 %"]
    assert low[1] > low[0] and low[1] > low[2], f"green at about 40 %: {low}"
    assert high[0] > high[1] and high[0] > high[2], f"red-orange at about 90 %: {high}"


def synth_with_overlapping_velocity_handles(folder):
    bundle = corpus_copy(SYNTH, folder)
    project = Path(bundle) / "project.json"
    data = json.loads(project.read_text(encoding="utf-8"))
    clip = next(box for box in data["graph"]["boxes"] if box["type"] == "MidiClip")
    notes = clip["props"]["notes"]
    notes.insert(2, {**notes[1], "n": 65, "len": notes[1]["len"] // 2})
    project.write_text(json.dumps(data), encoding="utf-8")
    return bundle


@test(project=synth_with_overlapping_velocity_handles, covers=["MIDI editor"])
def dragging_overlapping_velocity_handles_edits_the_selected_note(app):
    """Select the lower note of a chord and drag its shared handle. Only that note changes."""
    clip = the_synth_clip(app)
    app.click(*clip_body(clip))
    app.wait(lambda: app.state()["view"]["selected_clips"] == [clip["id"]], "the Synth clip selected")
    if "pianoroll" not in app.state()["shown"]:
        app.menu("View", "MIDI Editor")

    def notes():
        return app.props(clip["id"])["notes"]

    def roll():
        return app.scene().get("piano_roll", {})

    before = notes()
    selected, other = (i for i, n in enumerate(before) if n["t"] == PPQN)
    grid_note = app.wait(
        lambda: next((n for n in roll().get("notes", []) if n["index"] == selected), None),
        "the chord's lower note in the piano roll",
    )
    app.click(*centre(grid_note["rect"]))

    def selected_handle_in_front():
        handles = roll().get("velocity_handles", [])
        if handles and handles[-1]["index"] == selected and handles[-1]["selected"]:
            return handles

    handles = app.wait(selected_handle_in_front, "the selected handle drawn last")
    handle = handles[-1]
    covered = next(h for h in handles if h["index"] == other)
    assert (handle["x"], handle["y"]) == (covered["x"], covered["y"]), handles
    app.drag((handle["x"], handle["y"]), (handle["x"], handle["y"] + 15))

    after = app.wait(lambda: (current if (current := notes()) != before else None), "a velocity edit")
    assert after[selected]["v"] < before[selected]["v"], after
    expected = [n.copy() for n in before]
    expected[selected]["v"] = after[selected]["v"]
    assert after == expected, after
    app.key("cmd+z")
    app.wait(lambda: notes() == before, "one undo restores the original velocities")
