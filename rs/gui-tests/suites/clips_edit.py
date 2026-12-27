"""The clip commands: split, glue, cut, copy, paste, duplicate, delete, ripple; the clip menu's
properties (mute, reverse, rename, colour, gain, loop); stretched clips; a MIDI clip's own items."""

from harness import centre, inside, span_px, test, until
from suites.clips import (body, clip_by_id, clips_of, locate, near, px_per_second,
                          start_of)

PLAIN = "audio-plain.zproj"
STRETCH = "stretch-warp.zproj"
MIDI = "midi-instrument.zproj"


def audio_ids(app):
    return {b["id"] for b in app.boxes("AudioClip")}


def select(app, *clips):
    """A click on the first clip, ⌘-clicks on the rest: exactly those selected."""
    app.click(*body(clips[0]))
    for c in clips[1:]:
        app.modclick(*body(c), "cmd")
    want = sorted(c["id"] for c in clips)
    app.wait(lambda: sorted(app.state()["view"]["selected_clips"]) == want, f"{[c['name'] for c in clips]} selected")


def menu_has(app, menu, item):
    """Whether menu bar menu lists item now (the menu opened and closed again)."""
    app.press("AXMenuItem", menu)
    items = app.wait(lambda: app.menu_items(), f"the {menu} menu open")
    app.key("escape")
    app.wait(lambda: not app.menu_items(), f"the {menu} menu closed")
    return item in items, items


# --- structural ------------------------------------------------------------------------------

@test(project=PLAIN, covers=["Structural"])
def split_at_playhead_cuts_the_selected_clip_in_two(app):
    """The toolbar's Split at Playhead on B1 with the playhead inside it: two clips meeting at the
    playhead, together as long as B1 was."""
    app.snap_off()
    b1 = app.clip("B1")
    p0 = app.props(b1["id"])
    # A plain click on a clip also locates the playhead there (C++ did so on mouse-up): select
    # first, then put the playhead inside B1.
    select(app, b1)
    pos = locate(app, 1.0)
    assert app.state()["view"]["selected_clips"] == [b1["id"]], "B1 still selected after the ruler click"
    app.button("Split at Playhead")
    ids = app.wait(lambda: (lambda l: l if len(l) == 2 else None)(clips_of(app, "Tone B")), "two clips on Tone B")
    parts = sorted((app.props(i) for i in ids), key=lambda p: p["startSec"])
    assert near(parts[0]["startSec"], p0["startSec"], 1e-6), f"the left part starts where B1 did: {parts[0]['startSec']}"
    assert near(parts[1]["startSec"], pos, 1e-3), f"the right part starts at the playhead {pos:.4f}: {parts[1]['startSec']}"
    total = parts[0]["lengthSec"] + parts[1]["lengthSec"]
    assert near(total, p0["lengthSec"], 1e-3), f"lengths {parts[0]['lengthSec']} + {parts[1]['lengthSec']} = {total}, B1 was {p0['lengthSec']}"
    assert near(parts[1]["offsetSec"], parts[0]["offsetSec"] + parts[0]["lengthSec"], 1e-3), f"the right part plays on: {parts}"


@test(project=PLAIN, covers=["Structural"])
def glue_makes_one_clip_of_two(app):
    """A1 and A2 selected, the toolbar's Glue Clips: one clip on Tone A from A1's start to A2's end."""
    a1, a2 = app.clip("A1"), app.clip("A2")
    end = app.props(a2["id"])["startSec"] + app.props(a2["id"])["lengthSec"]
    select(app, a1, a2)
    app.button("Glue Clips")
    ids = app.wait(lambda: (lambda l: l if len(l) == 1 and l[0] not in (a1["id"], a2["id"]) else None)(clips_of(app, "Tone A")),
                   "one new clip on Tone A", timeout=15)
    p = app.props(ids[0])
    assert near(p["startSec"], 0.0, 1e-3), f"the glued clip starts at A1's start: {p['startSec']}"
    assert near(p["lengthSec"], end, 2e-3), f"and runs to A2's end {end}: {p['lengthSec']}"
    app.key("cmd+z")
    app.wait(lambda: sorted(clips_of(app, "Tone A")) == sorted([a1["id"], a2["id"]]), "one undo gives A1 and A2 back")


@test(project=PLAIN, covers=["Structural"])
def duplicate_puts_a_copy_right_after_the_clip(app):
    """The toolbar's Duplicate Clips on B1: a copy of the same media starting where B1 ends,
    selected in its place."""
    b1 = app.clip("B1")
    p0 = app.props(b1["id"])
    select(app, b1)
    app.button("Duplicate Clips")
    ids = app.wait(lambda: (lambda l: l if len(l) == 2 else None)(clips_of(app, "Tone B")), "a copy on Tone B")
    copy = next(i for i in ids if i != b1["id"])
    p = app.props(copy)
    assert p["media"] == p0["media"], f"the same media: {p['media']} vs {p0['media']}"
    assert near(p["startSec"], p0["startSec"] + p0["lengthSec"], 1e-3), f"after B1: {p['startSec']}"
    assert app.state()["view"]["selected_clips"] == [copy], app.state()["view"]["selected_clips"]


@test(project=PLAIN, covers=["Structural"])
def copy_and_paste_puts_the_clip_at_the_playhead(app):
    """⌘C on A2, the playhead moved to 4 s, ⌘V: a second clip of A2's media at the playhead; A2
    stays."""
    app.snap_off()
    a2 = app.clip("A2")
    media = app.props(a2["id"])["media"]
    before = audio_ids(app)
    select(app, a2)
    app.key("cmd+c")
    pos = locate(app, 4.0)
    app.key("cmd+v")
    new = app.wait(lambda: audio_ids(app) - before, "a pasted clip")
    p = app.props(new.pop())
    assert p["media"] == media, f"A2's media: {p['media']} vs {media}"
    assert near(p["startSec"], pos, 1e-3), f"at the playhead {pos:.4f}: {p['startSec']}"
    assert a2["id"] in audio_ids(app), "A2 itself stays"


@test(project=PLAIN, covers=["Structural"])
def cut_removes_the_clip_and_paste_brings_it_back_elsewhere(app):
    """The clip menu's Cut on A2 takes it away; Edit > Paste Clips at 5 s puts it back there."""
    app.snap_off()
    a2 = app.clip("A2")
    media = app.props(a2["id"])["media"]
    app.context_menu(*body(a2), "Cut")
    app.wait(lambda: a2["id"] not in audio_ids(app), "A2 cut")
    before = audio_ids(app)
    pos = locate(app, 5.0)
    app.menu("Edit", "Paste Clips")
    new = app.wait(lambda: audio_ids(app) - before, "a pasted clip")
    p = app.props(new.pop())
    assert p["media"] == media and near(p["startSec"], pos, 1e-3), f"A2's audio at {pos:.4f}: {p['media']} at {p['startSec']}"


@test(project=PLAIN, covers=["Structural"])
def delete_removes_the_selected_clip_and_undo_brings_it_back(app):
    """⌫ on the selected B1 deletes it; ⌘Z brings it back with its properties."""
    b1 = app.clip("B1")
    p0 = app.props(b1["id"])
    select(app, b1)
    app.key("backspace")
    app.wait(lambda: b1["id"] not in audio_ids(app), "B1 deleted")
    app.key("cmd+z")
    app.wait(lambda: b1["id"] in audio_ids(app), "undo brought B1 back")
    assert app.props(b1["id"]) == p0, f"as it was: {app.props(b1['id'])} vs {p0}"


@test(project=PLAIN, covers=["Ripple edit"])
def ripple_per_track_closes_the_gap_a_delete_leaves(app):
    """Edit > Ripple Edit cycles Off -> Per-Track; deleting A1 then pulls A2 earlier by A1's
    length, and the other track's B1 stays."""
    ok, items = menu_has(app, "Edit", "Ripple Edit: Off")
    assert ok, f"ripple off to begin with: {items}"
    app.menu("Edit", "Ripple Edit: Off")
    ok, items = menu_has(app, "Edit", "Ripple Edit: Per-Track")
    assert ok, f"the menu names the mode: {items}"
    a1, a2, b1 = app.clip("A1"), app.clip("A2"), app.clip("B1")
    gap = app.props(a1["id"])["lengthSec"]
    s2, sb = start_of(app, a2["id"]), start_of(app, b1["id"])
    select(app, a1)
    app.key("backspace")
    app.wait(lambda: a1["id"] not in audio_ids(app), "A1 deleted")
    after = app.wait(lambda: (lambda s: s if s < s2 - 1e-3 else None)(start_of(app, a2["id"])), "A2 rippled earlier")
    assert near(after, s2 - gap, 1e-3), f"A2 {s2} -> {after}, expected {s2 - gap}"
    assert near(start_of(app, b1["id"]), sb, 1e-6), f"B1 on another track stays: {sb} -> {start_of(app, b1['id'])}"


# --- properties ------------------------------------------------------------------------------

@test(project=PLAIN, covers=["Properties"])
def the_clip_menu_mutes_and_reverses_a_clip(app):
    """A1's menu: Mute mutes it (and it is drawn muted); Reverse reverses it; each undoes alone."""
    a1 = app.clip("A1")
    app.context_menu(*body(a1), "Mute")
    app.wait(lambda: app.props(a1["id"])["muted"], "A1 muted")
    app.wait(lambda: clip_by_id(app, a1["id"])["muted"], "A1 drawn muted")
    app.context_menu(*body(a1), "Reverse")
    app.wait(lambda: app.props(a1["id"])["reversed"], "A1 reversed")
    app.key("cmd+z")
    app.wait(lambda: not app.props(a1["id"])["reversed"], "undo took the reverse back")
    assert app.props(a1["id"])["muted"], "and left the mute"


@test(project=PLAIN, covers=["Properties", "In-place editing"])
def rename_from_the_clip_menu_types_a_name_over_the_clip(app):
    """A1's menu: Rename opens a field over its name; typed and Return, the clip is named so."""
    a1 = app.clip("A1")
    app.context_menu(*body(a1), "Rename")
    # The field opens with the old name selected: typing replaces it.
    app.type("Verse")
    app.key("return")
    app.wait(lambda: app.props(a1["id"])["name"] == "Verse", "A1 named Verse")
    app.wait(lambda: clip_by_id(app, a1["id"])["name"] == "Verse", "and drawn so")


@test(project=PLAIN, covers=["Properties"])
def clip_colour_from_the_menu_colours_the_clip_and_default_takes_it_back(app):
    """A1's menu: Clip Colour > Red stores the palette's red; Default (track colour) clears it."""
    a1 = app.clip("A1")
    app.context_menu(*body(a1), "Clip Colour", "Red")
    app.wait(lambda: (app.props(a1["id"]).get("colour", 0) & 0xFFFFFFFF) == 0xFFE06C4F,
             f"A1 red (0xffe06c4f), is {app.props(a1['id']).get('colour')}")
    app.context_menu(*body(a1), "Clip Colour", "Default (track colour)")
    app.wait(lambda: app.props(a1["id"]).get("colour", 0) == 0, "A1 back to its track's colour")


@test(project=PLAIN, covers=["Properties"])
def normalize_and_reset_gain_from_the_clip_menu(app):
    """A1 (saved at 0.8): Normalize sets a gain from its peak; Reset Gain puts 0 dB back."""
    a1 = app.clip("A1")
    assert near(app.props(a1["id"])["gain"], 0.8, 1e-6), app.props(a1["id"])["gain"]
    app.context_menu(*body(a1), "Normalize")
    g = app.wait(lambda: (lambda g: g if abs(g - 0.8) > 1e-3 else None)(app.props(a1["id"])["gain"]), "A1 normalized")
    assert g > 0.8, f"a sine below full scale gains: {g}"
    app.context_menu(*body(a1), "Reset Gain")
    app.wait(lambda: app.props(a1["id"])["gain"] == 1.0, "A1 at 0 dB")


@test(project=PLAIN, covers=["Clip loop"])
def the_loop_switch_loops_a_clip_and_its_right_edge_then_runs_past_its_audio(app):
    """A click on A2's loop switch (lower right corner) loops it without selecting it; its right
    edge then drags past the end of its file."""
    app.snap_off()
    a2 = app.clip("A2")
    p0 = app.props(a2["id"])
    assert not p0["loopEnabled"]
    x, y, w, h = a2["rect"]
    app.click(x + w - 3 - 7.5, y + h - 3 - 7.5)
    app.wait(lambda: app.props(a2["id"])["loopEnabled"], "A2 looped")
    assert a2["id"] not in app.state()["view"]["selected_clips"], "the switch selects nothing"
    pps = px_per_second(app)
    app.drag((x + w - 2, y + h * 0.4), (x + w - 2 + 0.5 * pps, y + h * 0.4))
    length = app.wait(lambda: (lambda l: l if l > p0["lengthSec"] + 0.1 else None)(app.props(a2["id"])["lengthSec"]),
                      "A2 longer than its audio")
    assert near(length, p0["lengthSec"] + 0.5, 3 / pps), f"length {length:.3f}, expected {p0['lengthSec'] + 0.5:.3f}"


@test(project=PLAIN, covers=["Clip loop", "Commands, shortcuts & menus"])
def edit_clip_loop_clip_toggles_the_selected_clips_loop(app):
    """Edit > Clip > Loop Clip on the selected B1 loops it; again unloops it."""
    b1 = app.clip("B1")
    select(app, b1)
    app.menu("Edit", "Clip", "Loop Clip")
    app.wait(lambda: app.props(b1["id"])["loopEnabled"], "B1 looped")
    app.menu("Edit", "Clip", "Loop Clip")
    app.wait(lambda: not app.props(b1["id"])["loopEnabled"], "B1 unlooped")


@test(project=PLAIN, covers=["TS-3", "TS-4", "W-2 \u2014 the warp UI"])
def the_time_and_pitch_menu_reaches_every_selected_clip_in_one_undo_step(app):
    """A1 and B1 selected, A1's menu: Preserve Formants turns it on for both and Follow Project
    Tempo for both, Reset Time & Pitch takes both back; each is one undo step."""
    a1, b1 = app.clip("A1"), app.clip("B1")
    select(app, a1, b1)
    app.context_menu(*body(a1), "Time & Pitch", "Preserve Formants")
    for c in (a1, b1):
        app.wait(lambda c=c: app.props(c["id"]).get("preserveFormants"), f"{c['name']} preserves formants")
    app.context_menu(*body(a1), "Time & Pitch", "Follow Project Tempo")
    for c in (a1, b1):
        app.wait(lambda c=c: app.props(c["id"]).get("followTempo"), f"{c['name']} follows the tempo")
    app.key("cmd+z")
    for c in (a1, b1):
        app.wait(lambda c=c: not app.props(c["id"]).get("followTempo"), f"one undo: {c['name']} stopped following")
        assert app.props(c["id"]).get("preserveFormants"), f"{c['name']} kept its formants"
    app.context_menu(*body(a1), "Time & Pitch", "Reset Time & Pitch")
    for c in (a1, b1):
        app.wait(lambda c=c: not app.props(c["id"]).get("preserveFormants"), f"{c['name']} reset")
    app.key("cmd+z")
    for c in (a1, b1):
        app.wait(lambda c=c: app.props(c["id"]).get("preserveFormants"), f"one undo: {c['name']} formants back")


@test(project=PLAIN, covers=["TS-3", "TS-4", "Time-stretch / pitch"])
def the_time_and_pitch_menu_greys_follow_tempo_and_formants_on_a_clip_that_cannot_stretch(app):
    """A1's Time & Pitch submenu offers Follow Project Tempo and Preserve Formants; once A1 is
    looped (a looped clip cannot stretch) both are greyed, the reason in the first one's name."""
    from harness import centre
    a1 = app.clip("A1")

    def rows():
        app.right_click(*body(a1))
        sub = app.wait(lambda: app.find_menu_item("Time & Pitch"), "the Time & Pitch item")
        app.click(*centre(sub["frame"]))
        app.wait(lambda: any((n or "").startswith("Follow Project Tempo") for n in app.menu_items()),
                 "the submenu open")
        found = {e["name"]: e["enabled"] for e in app.open_menu_elements()
                 if e["role"].startswith("AXMenuItem")
                 and ((e["name"] or "").startswith(("Follow Project Tempo", "Preserve Formants")))}
        app.key("escape")
        app.key("escape")
        app.wait(lambda: not app.menu_items(), "the menu closed")
        return found

    can = rows()
    assert can.get("Follow Project Tempo") is True and can.get("Preserve Formants") is True, f"on: {can}"
    select(app, a1)
    app.menu("Edit", "Clip", "Loop Clip")
    app.wait(lambda: app.props(a1["id"])["loopEnabled"], "A1 looped")
    cannot = rows()
    follow = [n for n in cannot if n.startswith("Follow Project Tempo")]
    assert follow and follow[0] != "Follow Project Tempo" and not cannot[follow[0]], f"Follow greyed with a reason: {cannot}"
    assert cannot.get("Preserve Formants") is False, f"Preserve Formants greyed: {cannot}"


# --- stretched clips, MIDI clips -------------------------------------------------------------

@test(project=STRETCH, covers=["Time-stretch / pitch"])
def a_stretched_clip_is_drawn_at_its_stretched_length_and_keeps_it_when_moved(app):
    """The Stretched clip (ratio 1.25, +3 semitones) is drawn as long as its stretched length,
    and a move keeps its ratio and its transpose."""
    app.snap_off()
    c = app.clip("Stretched")
    p0 = app.props(c["id"])
    # stretch-warp's tempo jumps from 120 to 90 BPM at beat 4 (2 s), inside the clip.
    want = span_px(app, p0["startSec"], p0["lengthSec"])
    assert near(c["rect"][2], want, 2), f"{c['rect'][2]:.1f} px for {p0['lengthSec']} s; the tempo map gives {want:.1f}"
    a = inside(c["rect"], 0.5, 0.85)
    app.drag(a, (a[0] + 40, a[1]))
    p1 = app.wait(lambda: (lambda p: p if p["startSec"] > p0["startSec"] + 0.01 else None)(app.props(c["id"])), "moved")
    for k in ("stretchRatio", "transpose", "lengthSec"):
        assert p1.get(k) == p0.get(k), f"{k}: {p0.get(k)} -> {p1.get(k)}"


def midi_clip(app):
    found = [c for c in app.clips() if c["kind"] == "Midi"]
    assert found, f"a MIDI clip on screen: {[(c['name'], c['kind']) for c in app.clips()]}"
    return found[0]


@test(project=MIDI, covers=["Properties", "Fades"])
def a_midi_clips_menu_fades_it_by_a_share_and_raises_its_level(app):
    """The MIDI clip's menu: Fade In > 1/4 fades in a quarter of its own length; Level > +6 dB
    doubles its gain (near enough)."""
    c = midi_clip(app)
    p0 = app.props(c["id"])
    x, y, w, h = c["rect"]
    at = (x + 20, y + h * 0.6)
    app.context_menu(*at, "Fade In", "1/4")
    want = p0["windowLengthTick"] // 4
    app.wait(lambda: app.props(c["id"]).get("fadeInTicks") == want, f"a fade-in of {want} ticks")
    app.context_menu(*at, "Level", "+6 dB")
    g = app.wait(lambda: (lambda g: g if g > p0["gain"] * 1.5 else None)(app.props(c["id"])["gain"]), "a louder clip")
    assert near(g, p0["gain"] * 10 ** (6 / 20), 1e-3), f"gain {g}, expected {p0['gain'] * 10 ** (6 / 20):.4f}"


# --- the Inspector's channels row -----------------------------------------------------------------

@test(project=PLAIN, covers=["Multichannel tracks"])
def the_inspector_offers_a_stereo_clips_channels_and_a_pick_is_one_undo_step(app):
    """A stereo clip selected with the Inspector shown offers its channels (the runtime reported
    the file's width); Right only sets the clip's channel mode, and one undo steps back to Stereo.
    (The corpus clips are the stereo files of `sine_wav`.)"""
    app.menu("View", "Inspector")
    app.wait(lambda: "inspector" in app.state()["shown"], "View > Inspector showed the Inspector")
    b1 = app.clip("B1")
    select(app, b1)
    # The row's button reads the current choice; Stereo is the first of the file's choices.
    shown = app.wait(lambda: next((e for e in app.ax() if (e["value"] or e["name"]) == "Stereo"), None),
                     "the Inspector's Channels button reading Stereo", 10)
    assert app.props(b1["id"]).get("channelMode", 0) == 0, app.props(b1["id"])
    app.click(*centre(shown["frame"]))
    app.pick("Right only", "the channel choice Right only")
    app.wait(lambda: app.props(b1["id"]).get("channelMode", 0) != 0, f"channel mode set: {app.props(b1['id'])}")
    app.key("cmd+z")
    app.wait(lambda: app.props(b1["id"]).get("channelMode", 0) == 0, "one undo step back to Stereo")
