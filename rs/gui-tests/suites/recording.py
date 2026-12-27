"""Recording: arming and the input, the punch region, Record and Stop, the count-in, loop
recording, and the take that becomes a clip with its audio in the project's media.

The tests that record open the audio input: they are slow (left out of a default run) and may
bring up macOS's microphone permission the first time. A machine with no input device skips them.
"""

import json
import os
import struct

from harness import Failure, Skip, centre, corpus_copy, saved_boxes, test, until

BAR = 2.0  # 120 BPM 4/4, the tempo of a new project
REFUSALS = ("Can't start recording", "No audio input", "Arm a track first")


def transport_until(app, test, what, timeout=5.0):
    """Waits for test(transport); a Failure with the transport last seen if it never holds."""
    seen = [None]

    def t():
        seen[0] = app.transport()
        return test(seen[0])
    if not until(t, timeout, 0.05):
        s = seen[0] or {}
        raise Failure(f"{what} (after {timeout} s; last: playing {s.get('playing')}, recording "
                      f"{s.get('recording')}, at {s.get('position', 0):.4f} s)")
    return seen[0]


def at(app, seconds, what):
    return transport_until(app, lambda t: abs(t["position"] - seconds) < 1e-3, f"{what}: at {seconds} s")


def root(app):
    return app.boxes("Root")[0]["props"]


def new_track(app):
    """⌘T: a new track; its box."""
    before = set(app.state()["tracks"])
    app.key("cmd+t")
    added = app.wait(lambda: [i for i in app.state()["tracks"] if i not in before], "⌘T added a track")
    return app.box(added[0])


def choose_default_input(app, name):
    """The header's IN pad, then Default (first channels): the track records the device's first
    channels."""
    app.click_rect(app.track(name)["slots"]["input"])
    item = app.wait(lambda: app.find_menu_item("Default (first channels)"), "the input menu")
    app.click(*centre(item["frame"]))


def armed_track(app):
    """A new track given the default input from its mixer strip's IN pad and armed from its
    header, as a person does; its id. (The strip's pad, not the header's: a choice from the
    header's IN menu is not applied -- the_input_menu_sets_what_the_track_records.)"""
    box = new_track(app)
    tid, name = box["id"], box["props"]["name"]
    strip = app.wait(lambda: next((s for s in app.strips() if s["name"] == name), None), f"{name}'s strip")
    app.click_rect(strip["in_pad"])
    app.pick("Default (first channels)")
    app.wait(lambda: app.props(tid).get("inputBus") == "", f"{name}'s input the first channels")
    app.click_rect(app.track(name)["slots"]["arm"])
    app.wait(lambda: app.props(tid).get("armed") is True, f"{name} armed")
    return tid


def refusal(app):
    """The text of a recording refusal alert up now, read from the AX tree only (never the probe
    while an alert is up), or None."""
    tree = app.ax()
    texts = [e["value"] or e["name"] or "" for e in tree if e["role"] == "AXStaticText"]
    hit = [t for t in texts if any(r in t for r in REFUSALS)]
    if hit and app.find("AXButton", "OK", tree=tree):
        return " / ".join(hit)
    return None


def record(app, how="cmd+r"):
    """Record from the key (or the toolbar button); an alert refusing it is answered, and a
    machine without an input skips the test."""
    if how == "button":
        app.button("Record")
    else:
        app.key(how)
    said = refusal(app)
    if said:
        app.answer_alert("OK")
        if "No audio input" in said:
            raise Skip(f"no audio input here: {said}")
        raise Failure(f"recording refused: {said}")


def audio_clips(app):
    return {b["id"]: b for b in app.boxes("AudioClip")}


def new_clip(app, before, timeout=10.0):
    """The one audio clip the stopped pass placed."""
    new = app.wait(lambda: [b for i, b in audio_clips(app).items() if i not in before],
                   "the take placed as a clip", timeout)
    assert len(new) == 1, f"one clip from one armed track: {[b['props'].get('name') for b in new]}"
    return new[0]


def stop(app):
    """The playhead just before Stop, then Stop from the toolbar."""
    last = app.transport()["position"]
    app.button("Stop")
    transport_until(app, lambda t: not t["recording"] and not t["playing"], "stopped")
    return last


# --- arming, the input, the punch region (no input opened) -----------------------------------

@test(covers=["Audio input, arm tracks"])
def the_header_arm_button_arms_and_disarms_the_track(app):
    """The R pip in a track's header arms it; pressed again it disarms it."""
    box = new_track(app)
    tid, name = box["id"], box["props"]["name"]
    assert box["props"].get("armed") is False, box["props"].get("armed")
    app.click_rect(app.track(name)["slots"]["arm"])
    app.wait(lambda: app.props(tid).get("armed") is True, f"{name} armed")
    app.click_rect(app.track(name)["slots"]["arm"])
    app.wait(lambda: app.props(tid).get("armed") is False, f"{name} disarmed")


@test(covers=["Audio input, arm tracks"])
def the_mixer_strips_arm_button_arms_the_track(app):
    """The arm button on the track's mixer strip arms it too."""
    box = new_track(app)
    tid, name = box["id"], box["props"]["name"]
    strip = app.wait(lambda: next((s for s in app.strips() if s["name"] == name), None), f"{name}'s strip")
    app.click_rect(strip["arm"])
    app.wait(lambda: app.props(tid).get("armed") is True, f"{name} armed from its strip")


@test(covers=["Audio input, arm tracks"])
def the_input_menu_sets_what_the_track_records(app):
    """IN > Default (first channels) gives a new track (input None) the device's first channels;
    IN > None takes them away again."""
    box = new_track(app)
    tid, name = box["id"], box["props"]["name"]
    assert box["props"].get("inputBus") == "(none)", box["props"].get("inputBus")
    choose_default_input(app, name)
    if not until(lambda: app.props(tid).get("inputBus") == "", 5):
        # Known app defect (2026-10-24): a choice from the HEADER's IN or OUT pad menu is not
        # applied -- the status bar says ": not wired yet" -- while the mixer strip's pads work.
        said = [e["value"] for e in app.ax() if e["role"] == "AXStaticText" and "wired" in (e["value"] or "")]
        raise Failure(f"IN > Default (first channels) on {name}'s header left inputBus "
                      f"{app.props(tid).get('inputBus')!r} (want ''); the status bar says {said}")
    app.click_rect(app.track(name)["slots"]["input"])
    item = app.wait(lambda: app.find_menu_item("None"), "the input menu's None")
    app.click(*centre(item["frame"]))
    app.wait(lambda: app.props(tid).get("inputBus") == "(none)", f"{name}'s input None again")


@test(slow=True, covers=["Input monitoring"])
def the_i_pip_and_the_strips_monitor_button_switch_a_tracks_input_monitoring(app):
    """Opens the audio input (monitoring wants it; may ask for the microphone). The I pip in a
    track's header turns monitoring on and off; the monitor button on its mixer strip turns it on
    again. What the person then hears is the engine's side of the row, proved in `cargo test`
    (`gui_tests_monitoring.rs`, on a fake device whose input is a known tone): a real run cannot
    feed the machine's microphone a known signal, so this test proves only that the pip and the
    button reach the track's `monitoring` flag, not that the input is heard."""
    box = new_track(app)
    tid, name = box["id"], box["props"]["name"]
    assert not box["props"].get("monitoring"), box["props"].get("monitoring")
    app.click_rect(app.track(name)["slots"]["monitor"])
    app.wait(lambda: app.props(tid).get("monitoring") is True, f"{name} monitoring from its header's I pip")
    app.click_rect(app.track(name)["slots"]["monitor"])
    app.wait(lambda: not app.props(tid).get("monitoring"), f"{name} not monitoring after the I pip again")
    strip = app.wait(lambda: next((s for s in app.strips() if s["name"] == name), None), f"{name}'s strip")
    app.click_rect(strip["monitor"])
    app.wait(lambda: app.props(tid).get("monitoring") is True, f"{name} monitoring from its strip's button")


@test(covers=["Audio input, arm tracks"])
def record_with_nothing_armed_says_why(app):
    """⌘R with no track armed starts nothing and says to arm a track first."""
    app.key("cmd+r")
    said = app.wait(lambda: refusal(app), "an alert saying why nothing records", timeout=8)
    assert "Arm a track first" in said, said
    app.answer_alert("OK")
    app.gone("AXButton", "OK")
    t = app.transport()
    assert not t["recording"] and not t["playing"], f"nothing started: {t}"


@test(covers=["Punch in/out"])
def punch_points_set_at_the_playhead_and_the_project_keeps_them(app):
    """Set Punch-In at bar 2, Set Punch-Out at bar 3, then Punch In/Out: the transport punches over
    2..4 s and the project's root keeps the region."""
    app.button("Next Bar")
    at(app, BAR, "Next Bar")
    app.button("Set Punch-In at Playhead")
    app.button("Next Bar")
    at(app, 2 * BAR, "Next Bar again")
    app.button("Set Punch-Out at Playhead")
    t = transport_until(app, lambda t: abs(t["punch_out"] - 2 * BAR) < 1e-3, "the punch-out set")
    assert abs(t["punch_in"] - BAR) < 1e-3, f"punch-in {t['punch_in']:.4f} s, expected {BAR}"
    assert not t["punch"], "setting the points does not switch punching on"
    app.button("Punch In/Out")
    transport_until(app, lambda t: t["punch"], "punching on")
    r = root(app)
    got = (r.get("viewPunchInSec"), r.get("viewPunchOutSec"), r.get("viewPunchEnabled"))
    assert got == (BAR, 2 * BAR, True), f"the root keeps the region: {got}"
    app.button("Punch In/Out")
    transport_until(app, lambda t: not t["punch"], "punching off")


@test(covers=["Punch in/out", "Transport"])
def loop_with_no_region_takes_the_punch_span(app):
    """Loop / Cycle with no loop region yet loops over the punch region."""
    app.button("Next Bar")
    app.button("Set Punch-In at Playhead")
    app.button("Next Bar")
    app.button("Set Punch-Out at Playhead")
    transport_until(app, lambda t: abs(t["punch_out"] - 2 * BAR) < 1e-3, "the punch region 2..4 s")
    app.button("Loop / Cycle")
    t = transport_until(app, lambda t: t["loop"], "looping on")
    assert (round(t["loop_start"], 3), round(t["loop_end"], 3)) == (BAR, 2 * BAR), \
        f"the loop {t['loop_start']:.4f}..{t['loop_end']:.4f} s, expected the punch span {BAR}..{2 * BAR}"


# --- recording (opens the input: slow) -------------------------------------------------------

@test(slow=True, covers=["Audio input, arm tracks",
                         "Live growing record block while recording; real waveform replaces it on stop"])
def a_recording_on_an_armed_track_becomes_a_clip_from_the_record_point(app):
    """Opens the audio input (may ask for the microphone). Armed with the default input, Record at
    bar 2 for about 1.5 s, Stop: one clip on the track from 2.0 s, as long as what was recorded,
    its audio a rec_ file, drawn in the track's lane."""
    tid = armed_track(app)
    app.button("Next Bar")
    at(app, BAR, "Next Bar")
    before = audio_clips(app)
    record(app, "button")
    transport_until(app, lambda t: t["recording"], "recording", timeout=5)
    transport_until(app, lambda t: t["position"] > BAR + 1.5, "recorded 1.5 s", timeout=6)
    last = stop(app)
    c = new_clip(app, before)
    p = c["props"]
    assert abs(p["startSec"] - BAR) < 0.01, f"from the record point: {p['startSec']:.4f} s, expected {BAR}"
    assert abs(p["lengthSec"] - (last - BAR)) < 0.3, \
        f"{p['lengthSec']:.3f} s long, {last - BAR:.3f} s were recorded"
    assert str(p.get("media", "")).startswith("rec_"), f"named as a recording: {p.get('media')}"
    assert c["id"] in app.props(tid).get("clips", []), "the clip is on the armed track"
    lane = app.track(app.props(tid)["name"])["lane"]
    shown = app.wait(lambda: next((s for s in app.clips() if s["id"] == c["id"]), None), "the clip drawn")
    x, y, w, h = shown["rect"]
    assert lane[1] - 1 <= y and y + h <= lane[1] + lane[3] + 1, f"inside the track's lane: {shown['rect']} {lane}"
    assert app.state()["dirty"], "the recording modified the project"


@test(slow=True, covers=["Audio input, arm tracks", "Project save/load"])
def a_saved_project_carries_the_recorded_audio(app):
    """Opens the audio input (may ask for the microphone). A recording, then File > Save As...: the
    bundle's media holds the take's WAV file under the name its clip gives."""
    armed_track(app)
    before = audio_clips(app)
    record(app)
    transport_until(app, lambda t: t["recording"] and t["position"] > 1.0, "recorded 1 s", timeout=6)
    stop(app)
    media = new_clip(app, before)["props"]["media"]
    target = os.path.join(app.workdir, "saved", "recorded.zproj")
    os.makedirs(os.path.dirname(target), exist_ok=True)
    app.menu("File", "Save As...")
    app.choose_path(target)
    app.wait(lambda: os.path.isfile(os.path.join(target, "project.json")), f"{target} written", timeout=10)
    f = os.path.join(target, "media", media)
    app.wait(lambda: os.path.isfile(f), f"{f} in the bundle", timeout=10)
    with open(f, "rb") as fh:
        head = fh.read(12)
    assert head[:4] == b"RIFF" and head[8:12] == b"WAVE", f"a WAV file: {head!r}"
    assert os.path.getsize(f) > 48000, f"about a second of audio: {os.path.getsize(f)} bytes"
    saved = [b["props"].get("media") for b in saved_boxes(target, "AudioClip")]
    assert media in saved, f"the saved clip names it: {saved}"


@test(slow=True, covers=["Audio input, arm tracks", "Transport"])
def space_while_recording_stops_and_keeps_the_take(app):
    """Opens the audio input (may ask for the microphone). ⌘R, then Space: the pass ends (there is
    no paused recording) and its take is placed."""
    armed_track(app)
    before = audio_clips(app)
    record(app)
    transport_until(app, lambda t: t["recording"] and t["position"] > 1.0, "recorded 1 s", timeout=6)
    app.key("space")
    t = transport_until(app, lambda t: not t["recording"], "Space ended the recording")
    assert not t["paused"], f"stopped, not paused: {t}"
    new_clip(app, before)


@test(slow=True, covers=["Punch in/out"])
def a_punched_recording_keeps_only_the_punch_region(app):
    """Opens the audio input (may ask for the microphone). Punch 2..4 s on, Record from 0 past
    4.5 s: the clip covers the punch region and nothing else."""
    armed_track(app)
    app.button("Next Bar")
    app.button("Set Punch-In at Playhead")
    app.button("Next Bar")
    app.button("Set Punch-Out at Playhead")
    app.button("Punch In/Out")
    transport_until(app, lambda t: t["punch"] and abs(t["punch_out"] - 2 * BAR) < 1e-3, "punch 2..4 s on")
    app.button("Return to Start")
    at(app, 0.0, "Return to Start")
    before = audio_clips(app)
    record(app)
    transport_until(app, lambda t: t["position"] > 2 * BAR + 0.5, "recorded past the punch-out", timeout=10)
    stop(app)
    p = new_clip(app, before)["props"]
    assert abs(p["startSec"] - BAR) < 0.02, f"starts at the punch-in: {p['startSec']:.4f} s"
    assert abs(p["lengthSec"] - BAR) < 0.05, f"ends at the punch-out: {p['lengthSec']:.4f} s long, expected {BAR}"


def slow_tempo(folder):
    """audio-plain at 60 BPM, so a bar is 4 s and a two-bar count-in outlasts a read of the AX
    tree. Its history goes: it describes the 120 BPM graph."""
    path = corpus_copy("audio-plain.zproj", folder)
    pj = os.path.join(path, "project.json")
    with open(pj, encoding="utf-8") as f:
        doc = json.load(f)
    for b in doc["graph"]["boxes"]:
        if b["type"] == "Root":
            b["props"]["tempo"] = 60.0
            b["props"]["tempoPoints"] = [{"beat": 0.0, "bpm": 60.0}]
    with open(pj, "w", encoding="utf-8") as f:
        json.dump(doc, f, indent=1)
    hist = os.path.join(path, "project.history.json")
    if os.path.exists(hist):
        os.remove(hist)
    return path


@test(slow=True, project=slow_tempo, settings={"ui.json": {"metronomeCountInBars": 2}},
      covers=["Record count-in"])
def a_count_in_plays_two_bars_before_it_records(app):
    """Opens the audio input (may ask for the microphone). At 60 BPM with a two-bar count-in, Record
    at bar 3 (8 s) rolls back to 0 and plays without recording; it records from 8 s, and the clip
    starts there."""
    armed_track(app)
    app.button("Next Bar")
    app.button("Next Bar")
    at(app, 8.0, "two bars on at 60 BPM")
    before = audio_clips(app)
    record(app)
    t = app.transport()
    assert t["playing"] and not t["recording"] and t["position"] < 8.0, \
        f"counting in: playing, not recording, before 8 s: {t}"
    t = transport_until(app, lambda t: t["recording"], "recording after the count-in", timeout=10)
    assert t["position"] >= 8.0 - 0.1, f"recording began at the record point: {t['position']:.3f} s"
    transport_until(app, lambda t: t["position"] > 9.0, "recorded a second", timeout=5)
    stop(app)
    p = new_clip(app, before)["props"]
    assert abs(p["startSec"] - 8.0) < 0.02, f"the clip starts at the record point: {p['startSec']:.4f} s"


def wav_seconds(path):
    """The length in seconds of a RIFF/WAVE file, from its fmt and data chunks (the take is float
    or integer PCM, which the standard library's `wave` does not read)."""
    with open(path, "rb") as fh:
        data = fh.read()
    assert data[:4] == b"RIFF" and data[8:12] == b"WAVE", f"a WAV file: {data[:12]!r}"
    pos, fmt = 12, None
    while pos + 8 <= len(data):
        tag, size = data[pos:pos + 4], struct.unpack("<I", data[pos + 4:pos + 8])[0]
        body = pos + 8
        if tag == b"fmt ":
            channels, rate, _, _, bits = struct.unpack("<HIIHH", data[body + 2:body + 16])
            fmt = (channels, rate, bits)
        elif tag == b"data":
            if fmt is None:
                raise AssertionError("the data chunk came before the fmt chunk")
            channels, rate, bits = fmt
            return size / (channels * (bits // 8)) / rate
        pos = body + size + (size & 1)
    raise AssertionError("no data chunk")


@test(slow=True, project=slow_tempo, settings={"ui.json": {"metronomeCountInBars": 1}},
      covers=["Pre-roll capture + clip window"])
def a_count_in_recording_keeps_its_pre_roll_as_a_hidden_head_of_the_clip(app):
    """Opens the audio input (may ask for the microphone). At 60 BPM with a one-bar count-in, Record
    at bar 3 (8 s) captures the bar before it (4 s); the clip starts at 8 s, its offset hides that
    4 s head (plus the device's latency), and after File > Save As... the take's file in the
    bundle's media is as long as the head and the visible part together."""
    armed_track(app)
    app.button("Next Bar")
    app.button("Next Bar")
    at(app, 8.0, "two bars on at 60 BPM")
    before = audio_clips(app)
    record(app)
    transport_until(app, lambda t: t["recording"] and t["position"] > 9.5, "recorded 1.5 s past the point",
                    timeout=12)
    stop(app)
    c = new_clip(app, before)
    p = c["props"]
    start, offset, length = p["startSec"], p.get("offsetSec", 0.0), p["lengthSec"]
    assert abs(start - 8.0) < 0.02, f"the clip starts at the record point: {start:.4f} s"
    assert 3.99 <= offset <= 4.5, \
        f"the one-bar pre-roll (4 s) and the latency are the hidden head: offsetSec {offset:.4f}"
    target = os.path.join(app.workdir, "saved", "preroll.zproj")
    os.makedirs(os.path.dirname(target), exist_ok=True)
    app.menu("File", "Save As...")
    app.choose_path(target)
    f = os.path.join(target, "media", p["media"])
    app.wait(lambda: os.path.isfile(f), f"{f} in the bundle", timeout=10)
    whole = wav_seconds(f)
    assert abs(whole - (offset + length)) < 0.05, \
        f"the file holds the head and the visible part: file {whole:.3f} s, offset {offset:.3f} + length {length:.3f}"
    assert whole - length >= 3.99, f"the pre-roll is in the file, not cut off: {whole - length:.3f} s before the clip"


@test(slow=True, covers=["Record count-in"])
def no_count_in_records_at_once(app):
    """Opens the audio input (may ask for the microphone). With the count-in at 0 (the default),
    Record records from where the playhead is, at once."""
    armed_track(app)
    record(app)
    t = transport_until(app, lambda t: t["recording"], "recording at once")
    assert t["position"] < 0.5, f"from the playhead, not after a count-in: {t['position']:.3f} s"
    stop(app)


@test(slow=True, covers=["Loop recording"])
def loop_recording_makes_a_take_per_pass(app):
    """Opens the audio input (may ask for the microphone). Loop 0..2 s, Record for two passes and a
    bit: a comp group over the loop on the track, one take a pass, the newest active."""
    tid = armed_track(app)
    app.button("Set Punch-In at Playhead")
    app.button("Next Bar")
    app.button("Set Punch-Out at Playhead")
    app.button("Loop / Cycle")
    transport_until(app, lambda t: t["loop"] and abs(t["loop_end"] - BAR) < 1e-3, "loop 0..2 s")
    app.button("Return to Start")
    at(app, 0.0, "Return to Start")
    record(app)
    transport_until(app, lambda t: t["recording"], "recording")
    wraps, last = [0], [app.transport()["position"]]

    def passes():
        p = app.transport()["position"]
        if p < last[0]:
            wraps[0] += 1
        last[0] = p
        return wraps[0] >= 2 and p > 0.5
    if not until(passes, 10, 0.05):
        raise Failure(f"two passes of the loop: {wraps[0]} wraps, at {last[0]:.3f} s")
    stop(app)
    groups = app.wait(lambda: app.props(tid).get("compGroups"), "a comp group on the track", timeout=10)
    cg = app.props(groups[0])
    takes = cg.get("takes", [])
    assert len(takes) >= 3, f"a take a pass (two whole passes and the third begun): {len(takes)}"
    assert abs(cg.get("startSec", -1) - 0.0) < 0.01 and abs(cg.get("loopLengthSec", 0) - BAR) < 0.01, \
        f"over the loop: start {cg.get('startSec')}, length {cg.get('loopLengthSec')}"
    names = [app.props(t).get("name") for t in takes]
    assert names[:3] == ["Take 1", "Take 2", "Take 3"], names
    assert cg.get("activeTake") == len(takes) - 1, f"the newest take active: {cg.get('activeTake')} of {len(takes)}"
    assert not app.props(tid).get("clips"), f"no loose clip beside the takes: {app.props(tid).get('clips')}"
