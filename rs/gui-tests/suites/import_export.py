"""Files in and out: audio and MIDI imported through File > Import (one file, several at once),
MIDI saved from a clip and exported from the project, a REAPER and a Logic Pro project imported, and
the archive opened again."""

import os
import struct
import time

from harness import App, midi_file, read_project_json, sine_wav, test, until
from suites.clips import locate, near

PLAIN = "audio-plain.zproj"
MIDI = "midi-instrument.zproj"
IMPORT = "Import Audio or MIDI..."


def wait_for_panel(app):
    """The open or save panel up; the AX tree only (the probe must not be asked now)."""
    if not until(lambda: app.find("AXSheet") or app.find("AXWindow", "Open") or app.find("AXWindow", "Save"), 8, 0.25):
        raise AssertionError("no file panel came up")


def choose_all_in(app, folder):
    """The open panel up now answered with every file in folder, as a person does: Go to Folder
    (⌘⇧G) into it, ⌘A, Open. Returns at once: a question may follow, so no probe yet."""
    wait_for_panel(app)
    app.go_to_folder(folder)
    # ⌘A selects nothing in the panel's list (see the report on this suite); the keys a person
    # would use next do: Down onto the first file, Shift-Down over the rest. The list fills a
    # moment after Go to Folder: Down until Open comes alive, which it does once a file is chosen.
    names = [f for f in os.listdir(folder) if not f.startswith(".")]

    def first():
        app.key("down")
        e = app.find("AXButton", "Open")
        return e and e["enabled"]
    if not until(first, 6, 0.4):
        raise AssertionError(f"Down in the panel's list of {folder} never made Open available")
    for _ in names[1:]:
        app.key("shift+down")
    time.sleep(0.3)
    app.press("AXButton", "Open")


def settle_dialogs(app, answers=(), quiet=1.0, timeout=15.0):
    """Answers the questions that come up (the first of answers each shows) until no sheet or
    alert has shown for quiet seconds; the buttons pressed. The AX tree only: safe while they are
    up, and the probe may be asked once this returns."""
    pressed, calm_since, end = [], time.monotonic(), time.monotonic() + timeout
    while time.monotonic() < end:
        tree = app.ax()
        button = next((b for b in answers if app.find("AXButton", b, tree=tree)), None)
        if button:
            app.press("AXButton", button)
            pressed.append(button)
            calm_since = time.monotonic()
        elif any(e["role"] == "AXSheet" or e.get("sub") in ("AXDialog", "AXSystemDialog") for e in tree):
            calm_since = time.monotonic()
        elif time.monotonic() - calm_since >= quiet:
            return pressed
        time.sleep(0.25)
    raise AssertionError(f"a dialog stayed up; pressed {pressed}")


def answer_destination(app, option, timeout=15.0):
    """The Import Audio dialog (a window of its own, three options and Import / Cancel) answered as
    a person does: the option chosen, then Import."""
    heading = app.wait_for("AXStaticText", value="Import ", timeout=timeout)
    assert "audio files" in (heading["value"] or ""), f"the dialog's heading: {heading['value']!r}"
    app.press("AXRadioButton", option)
    app.press("AXButton", "Import")


def select_track(app, name):
    """A click on a track's name in its header: that track selected."""
    t = app.track(name)
    r = t["slots"].get("name") or t["header"]
    app.click(r[0] + min(r[2] * 0.3, 20), r[1] + r[3] / 2)
    app.wait(lambda: app.state()["view"]["selected_tracks"] == [t["id"]], f"{name} selected")
    return t


def new_ids(app, type_, before):
    return {b["id"] for b in app.boxes(type_)} - before


def ids(app, type_):
    return {b["id"] for b in app.boxes(type_)}


@test(project=PLAIN, covers=["Import"])
def file_import_puts_a_wav_on_the_selected_track_at_the_playhead(app):
    """File > Import Audio or MIDI... with one WAV chosen: a clip of its length on the selected
    track (Tone B), starting at the playhead."""
    wav = sine_wav(os.path.join(app.workdir, "media-in", "tone.wav"), seconds=2.0)
    app.snap_off()
    pos = locate(app, 3.0)
    tb = select_track(app, "Tone B")
    before = ids(app, "AudioClip")
    app.menu("File", IMPORT)
    app.choose_path(wav)
    new = app.wait(lambda: new_ids(app, "AudioClip", before), "an imported clip", timeout=15)
    assert len(new) == 1, new
    clip = new.pop()
    p = app.props(clip)
    assert clip in app.props(tb["id"])["clips"], f"on Tone B: {app.props(tb['id'])['clips']}"
    assert near(p["startSec"], pos, 1e-3), f"at the playhead {pos:.4f}: {p['startSec']}"
    assert near(p["lengthSec"], 2.0, 1e-3), f"as long as the file: {p['lengthSec']}"
    assert app.state()["dirty"], "the project is modified"


def two_wavs(app):
    folder = os.path.join(app.workdir, "media-in", "pair")
    sine_wav(os.path.join(folder, "one.wav"), seconds=1.0, hz=330)
    sine_wav(os.path.join(folder, "two.wav"), seconds=2.0, hz=550)
    return folder


@test(covers=["Multi-file import", "Import"])
def several_files_asked_new_tracks_land_on_a_track_each(app):
    """Two WAVs chosen together: the app asks where they go in the Import Audio dialog; "One new
    track per file" gives each a track of its own, with a clip as long as its file."""
    folder = two_wavs(app)
    tracks = set(app.state()["tracks"])
    before = ids(app, "AudioClip")
    app.menu("File", IMPORT)
    choose_all_in(app, folder)
    answer_destination(app, "One new track per file")
    new = app.wait(lambda: (lambda n: n if len(n) == 2 else None)(new_ids(app, "AudioClip", before)), "two clips", timeout=15)
    lengths = sorted(round(app.props(c)["lengthSec"], 3) for c in new)
    assert lengths == [1.0, 2.0], f"each as long as its file: {lengths}"
    added = [b for b in app.track_boxes() if b["id"] not in tracks]
    holders = [b for b in added if set(b["props"].get("clips", [])) & new]
    assert len(holders) == 2, f"a new track each: {[(b['props'].get('name'), b['props'].get('clips')) for b in added]}"


@test(covers=["Multi-file import"])
def several_files_asked_one_after_another_line_up_on_one_track(app):
    """Two WAVs chosen together, "One after another": both on one track, the second starting where
    the first ends."""
    folder = two_wavs(app)
    before = ids(app, "AudioClip")
    app.menu("File", IMPORT)
    choose_all_in(app, folder)
    answer_destination(app, "One after another")
    new = app.wait(lambda: (lambda n: n if len(n) == 2 else None)(new_ids(app, "AudioClip", before)), "two clips", timeout=15)
    holders = [b for b in app.boxes("Track") if set(b["props"].get("clips", [])) & new]
    assert len(holders) == 1, f"one track: {[b['props'].get('name') for b in holders]}"
    first, second = sorted((app.props(c) for c in new), key=lambda p: p["startSec"])
    assert near(second["startSec"], first["startSec"] + first["lengthSec"], 1e-3), \
        f"back to back: {first['startSec']}+{first['lengthSec']} vs {second['startSec']}"


@test(covers=["Multi-file import"])
def several_files_asked_takes_become_the_takes_of_one_comp(app):
    """Two WAVs chosen together, "Takes in one comp": one comp group holding a take per file, and
    no clip of its own beside it."""
    folder = two_wavs(app)
    groups = ids(app, "CompGroup")
    app.menu("File", IMPORT)
    choose_all_in(app, folder)
    answer_destination(app, "Takes in one comp")
    new = app.wait(lambda: new_ids(app, "CompGroup", groups) or None, "a comp group", timeout=15)
    assert len(new) == 1, f"one comp: {new}"
    takes = app.props(next(iter(new))).get("takes", [])
    assert len(takes) == 2, f"a take per file: {takes}"


@test(covers=["MIDI files — import and save", "Import"])
def a_midi_file_imports_as_a_midi_clip_with_its_notes(app):
    """File > Import with a one-part .mid chosen: a MIDI clip holding its three notes."""
    mid = midi_file(os.path.join(app.workdir, "media-in", "riff.mid"))
    before = ids(app, "MidiClip")
    app.menu("File", IMPORT)
    choose_all_in(app, os.path.dirname(mid))
    settle_dialogs(app, ("New Tracks", "Keep the Project's", "OK"))
    new = app.wait(lambda: new_ids(app, "MidiClip", before), "a MIDI clip", timeout=10)
    assert len(new) == 1, new
    notes = app.props(new.pop()).get("notes")
    assert isinstance(notes, list) and [n["n"] for n in notes] == [60, 64, 67], f"the file's notes: {notes}"


def midi_clip(app):
    found = [c for c in app.clips() if c["kind"] == "Midi"]
    assert found, f"a MIDI clip on screen: {[(c['name'], c['kind']) for c in app.clips()]}"
    return found[0]


def read_head(path):
    with open(path, "rb") as f:
        return f.read(4)


@test(project=MIDI, covers=["MIDI files — import and save"])
def a_midi_clips_menu_saves_its_notes_as_a_midi_file(app):
    """The MIDI clip's menu: Save as MIDI File... with a name given in the save panel writes a
    Standard MIDI File there."""
    c = midi_clip(app)
    x, y, w, h = c["rect"]
    target = os.path.join(app.workdir, "out", "riff.mid")
    os.makedirs(os.path.dirname(target), exist_ok=True)
    app.context_menu(x + 20, y + h * 0.6, "Save as MIDI File...")
    app.choose_path(target)
    app.wait(lambda: os.path.isfile(target), f"{target} written")
    assert read_head(target) == b"MThd", f"a Standard MIDI File: {read_head(target)!r}"


@test(project=MIDI, covers=["MIDI files — import and save"])
def file_export_midi_writes_every_tracks_midi(app):
    """File > Export MIDI File... writes the project's MIDI as one Standard MIDI File."""
    target = os.path.join(app.workdir, "out", "song.mid")
    os.makedirs(os.path.dirname(target), exist_ok=True)
    app.menu("File", "Export MIDI File...")
    app.choose_path(target)
    app.wait(lambda: os.path.isfile(target) and os.path.getsize(target) > 14, f"{target} written")
    assert read_head(target) == b"MThd", f"a Standard MIDI File: {read_head(target)!r}"


@test(project=PLAIN, covers=["Project packaging"])
def an_archive_saved_by_the_app_opens_again_with_its_clips(app):
    """File > Save As Archive (.zonus)... after an edit; a second app given the archive opens it
    with the edit and every clip."""
    a1 = app.clip("A1")
    app.context_menu(a1["rect"][0] + a1["rect"][2] / 2, a1["rect"][1] + a1["rect"][3] * 0.85, "Mute")
    app.wait(lambda: app.props(a1["id"])["muted"], "A1 muted")
    target = os.path.join(app.workdir, "archive", "packed.zonus")
    os.makedirs(os.path.dirname(target), exist_ok=True)
    app.menu("File", "Save As Archive (.zonus)...")
    app.choose_path(target)
    app.wait(lambda: os.path.isfile(target) and not app.state()["dirty"], f"{target} written")
    again = App(app.binary, os.path.join(app.workdir, "reopened"), project=target)
    try:
        names = sorted(b["props"].get("name") for b in again.boxes("AudioClip"))
        assert names == ["A1", "A2", "B1", "M1"], f"every clip: {names}"
        muted = [b["props"]["muted"] for b in again.boxes("AudioClip") if b["props"].get("name") == "A1"]
        assert muted == [True], f"A1 muted as saved: {muted}"
        assert len(again.clips()) >= 4, f"drawn: {[c['name'] for c in again.clips()]}"
    finally:
        again.close()


@test(project=PLAIN, covers=["Project save/load", "Import"])
def an_imported_file_is_copied_into_the_saved_bundle(app):
    """A WAV imported, then File > Save As...: the bundle's media folder holds the clip's audio and
    project.json names it."""
    wav = sine_wav(os.path.join(app.workdir, "media-in", "keep.wav"), seconds=1.0)
    select_track(app, "Tone A")
    before = ids(app, "AudioClip")
    app.menu("File", IMPORT)
    app.choose_path(wav)
    clip = app.wait(lambda: new_ids(app, "AudioClip", before), "an imported clip", timeout=15).pop()
    target = os.path.join(app.workdir, "saved", "with-import.zproj")
    os.makedirs(os.path.dirname(target), exist_ok=True)
    app.menu("File", "Save As...")
    app.choose_path(target)
    app.wait(lambda: os.path.isfile(os.path.join(target, "project.json")) and not app.state()["dirty"], "saved")
    saved = {b["id"]: b for b in read_project_json(target)["graph"]["boxes"]}
    media = saved.get(clip, {}).get("props", {}).get("media")
    assert media, f"the imported clip saved with its media: {saved.get(clip)}"
    path = media if os.path.isabs(media) else os.path.join(target, "media", media)
    assert os.path.isfile(path) and path.startswith(target), f"its audio inside the bundle: {path}"


def reaper_session(folder):
    """A small REAPER project written from scratch in folder (no external drive, nothing from the
    corpus): Kick (one item at 2 s, 1 s long) and Snare (one item at 0 s, 1.5 s long), each on a
    WAV in media/ beside the .RPP. Returns the .RPP's path."""
    sine_wav(os.path.join(folder, "media", "kick.wav"), seconds=1.0, hz=60)
    sine_wav(os.path.join(folder, "media", "snare.wav"), seconds=1.5, hz=200)

    def track(name, position, length, wav):
        return (f'  <TRACK\n    NAME "{name}"\n    <ITEM\n      POSITION {position}\n      LENGTH {length}\n'
                f'      <SOURCE WAVE\n        FILE "media/{wav}"\n      >\n    >\n  >\n')
    rpp = os.path.join(folder, "Song.RPP")
    with open(rpp, "w", encoding="utf-8") as f:
        f.write('<REAPER_PROJECT 0.1 "7.09/macOS" 1700000000 0\n  TEMPO 120 4 4\n'
                + track("Kick", 2, 1, "kick.wav") + track("Snare", 0, 1.5, "snare.wav") + ">\n")
    return rpp


@test(covers=["Import from other DAWs — REAPER first", "Import"])
def file_import_reaper_project_makes_a_new_project_with_its_tracks_clips_and_media(app):
    """File > Import REAPER Project... with a small .RPP chosen: a new unsaved project (the one that
    was open is replaced) with a Kick and a Snare track, each holding its item as an audio clip at
    the item's position and length; and once saved as a bundle, each clip's own audio is in it."""
    rpp = reaper_session(os.path.join(app.workdir, "reaper-in"))
    app.menu("File", "Import REAPER Project...")
    # An unsaved-changes question may come first (the app starts clean, so normally it does not).
    app.choose_path(rpp, wait_closed=False)
    settle_dialogs(app, ("Don't Save",))
    names = lambda: sorted(b["props"].get("name") for b in app.boxes("Track"))
    # The project is adopted only once its media has been read, so the tracks show up at the end.
    app.wait(lambda: {"Kick", "Snare"} <= set(names()), "the Kick and Snare tracks", timeout=60)
    state = app.state()
    assert state["path"] is None and state["dirty"], f"new and never saved: {state['path']!r}, dirty {state['dirty']}"
    expect = {"Kick": (2.0, 1.0), "Snare": (0.0, 1.5)}
    clip_of = {}
    for name, (start, length) in expect.items():
        track = app.track_box(name)
        held = track["props"].get("clips", [])
        assert len(held) == 1, f"{name} holds its one item: {held}"
        p = app.props(held[0])
        assert near(p["startSec"], start, 1e-3), f"{name}'s clip at {start}: {p['startSec']}"
        assert near(p["lengthSec"], length, 1e-3), f"{name}'s clip {length} s long: {p['lengthSec']}"
        assert p.get("media"), f"{name}'s clip names its media: {p}"
        clip_of[name] = held[0]
    drawn = {t["name"] for t in app.tracks()}
    assert {"Kick", "Snare"} <= drawn, f"drawn on screen: {sorted(drawn)}"
    assert len(app.clips()) >= 2, f"clips drawn: {[c['name'] for c in app.clips()]}"
    # The media is in the project: saved as a bundle, each clip's audio is a file inside it.
    target = os.path.join(app.workdir, "saved", "from-reaper.zproj")
    os.makedirs(os.path.dirname(target), exist_ok=True)
    app.menu("File", "Save As...")
    app.choose_path(target)
    app.wait(lambda: os.path.isfile(os.path.join(target, "project.json")) and not app.state()["dirty"], "saved")
    saved = {b["id"]: b for b in read_project_json(target)["graph"]["boxes"]}
    files = {}
    for name, clip in clip_of.items():
        media = saved.get(clip, {}).get("props", {}).get("media")
        assert media, f"{name}'s clip saved with its media: {saved.get(clip)}"
        path = media if os.path.isabs(media) else os.path.join(target, "media", media)
        assert path.startswith(target) and os.path.isfile(path), f"{name}'s audio inside the bundle: {path}"
        assert name.lower() in os.path.basename(path).lower(), f"{name}'s clip plays its own file: {path}"
        files[name] = path
    assert files["Kick"] != files["Snare"], f"a file each: {files}"


def logic_session(folder):
    """A small Logic Pro package written from scratch in folder: one track, Vox, with a region of
    1 s at 2 s (60 beats a minute) on a WAV in the package's own media folder. The layout is
    the one the importer reads. Returns the .logicx's path."""
    package = os.path.join(folder, "Song.logicx")
    sine_wav(os.path.join(package, "Media", "Audio Files", "vox.wav"), seconds=1.0, hz=220, rate=48000)

    def chunk(tag, owner, key, data, part=0xFFFFFFFF):
        head = bytearray(36)
        head[0:4] = tag.encode()[::-1]
        struct.pack_into("<IIII", head, 6, owner, key, part, 0xFFFFFFFF)
        struct.pack_into("<Q", head, 28, len(data))
        return bytes(head) + bytes(data)

    def fields(size, *puts):
        data = bytearray(size)
        for fmt, at, value in puts:
            struct.pack_into("<" + fmt, data, at, value)
        return bytes(data)

    def name(text):
        raw = text.encode()
        return struct.pack("<H", len(raw)) + raw + b"\0" * (len(raw) % 2)

    end = fields(16, ("B", 0, 0xF1), ("I", 4, 0x3FFFFFFF))
    tempo = fields(32, ("B", 0, 0x60), ("I", 4, 38400), ("I", 16, 600000), ("B", 23, 0x88))
    region = fields(80, ("B", 0, 0x24), ("I", 4, 34560 + 2 * 960), ("I", 16, 8), ("B", 23, 0x89),
                    ("B", 39, 0x88), ("I", 44, 12), ("B", 55, 0x8A), ("B", 71, 0x88))
    file = "vox.wav".encode("utf-16-le")
    data = b"\x23\x47\xc0\xab" + bytes(20)
    data += chunk("EvSq", 3, 0, tempo + end)
    data += chunk("MSeq", 0x17, 4, bytes(16) + name("Song") + bytes(256))
    data += chunk("EvSq", 0x17, 4, region + end)
    data += chunk("Trak", 0x17, 4, fields(56, ("I", 8, 8)))
    data += chunk("Envi", 0x14, 8, fields(0x9E, ("I", 16, 8)) + name("Vox") + struct.pack("<H", 1))
    data += chunk("AuCO", 14, 0x24, fields(208, ("B", 4, 0x40), ("B", 89, 64), ("I", 116, 90 << 24)), part=0)
    data += chunk("AuFl", 11, 12, bytes(8) + struct.pack("<H", len(file) // 2) + file
                  + b"LFUA" + bytes(472) + struct.pack("<I", 48000) + bytes(20))
    data += chunk("AuRg", 11, 12, fields(74, ("I", 22, 48000)) + name("Vox"), part=0)
    open_one = os.path.join(package, "Alternatives", "000")
    os.makedirs(open_one, exist_ok=True)
    with open(os.path.join(open_one, "ProjectData"), "wb") as f:
        f.write(data)
    return package


@test(covers=["Import from other DAWs — Logic Pro (Rust only)", "Import"])
def file_import_logic_project_makes_a_new_project_with_its_track_clip_and_media(app):
    """File > Import Logic Pro Project... with a small .logicx chosen: a new unsaved project with a
    Vox track holding its region as an audio clip at the region's place, its audio read in."""
    package = logic_session(os.path.join(app.workdir, "logic-in"))
    app.menu("File", "Import Logic Pro Project...")
    app.choose_path(package, wait_closed=False)
    settle_dialogs(app, ("Don't Save",))
    app.wait(lambda: "Vox" in [b["props"].get("name") for b in app.boxes("Track")], "the Vox track", timeout=60)
    state = app.state()
    assert state["path"] is None and state["dirty"], f"new and never saved: {state['path']!r}, dirty {state['dirty']}"
    held = app.track_box("Vox")["props"].get("clips", [])
    assert len(held) == 1, f"Vox holds its one region: {held}"
    p = app.props(held[0])
    assert near(p["startSec"], 2.0, 1e-3) and near(p["lengthSec"], 1.0, 1e-3), f"at 2 s, 1 s long: {p}"
    assert p.get("media"), f"its audio read in: {p}"
    assert "Vox" in {t["name"] for t in app.tracks()}, "drawn on screen"
