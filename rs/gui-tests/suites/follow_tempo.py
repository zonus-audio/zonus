"""Time & Pitch on clips (stretch to a length, to a tempo) and following the project tempo on a comp
and its takes: the menu a person opens, the number typed over the clip, the tempo lane dragged."""

from harness import centre, inside, span_px, test
from suites.clips import body, near
from suites.timeline import strip, tempo_points, y_for_bpm

PLAIN = "audio-plain.zproj"
COMPS = "comps.zproj"  # tempo 120; Take A (2 s) and Take B (2 s, slid 0.5 s) under a 2.5 s comp


def select(app, clip):
    app.click(*body(clip))
    app.wait(lambda: app.state()["view"]["selected_clips"] == [clip["id"]], f"{clip['name']} selected")


def type_in_field(app, text, what):
    """The in-place value field a Time & Pitch item opens over the clip: the text typed (the field
    opens with its text selected) and Return."""
    app.wait(lambda: app.focused_field(), f"the {what} field with the focus", 8)
    app.type(text)
    app.key("return")
    app.wait(lambda: not app.focused_field(), f"Return closed the {what} field", 8)


def comp_result(app):
    found = [c for c in app.clips() if c["kind"] == "Comp"]
    assert found, f"a comp result on screen: {[(c['name'], c['kind']) for c in app.clips()]}"
    return found[0]


def comp_segments(app, cg):
    p = app.props(cg)
    return [(s["take"], s["fromSec"], s["toSec"]) for s in p["comps"][p.get("activeComp", 0)]["comp"]]


def follow_tempo_on_the_comp(app):
    """The comp result's own menu: Follow Tempo ticked."""
    comp = comp_result(app)
    app.context_menu(*inside(comp["rect"], 0.25, 0.85), "Follow Tempo")
    app.wait(lambda: app.props(comp["id"]).get("followTempo"), "the comp follows the tempo")
    return comp


def drag_the_first_tempo_point_down(app):
    """The tempo lane's first point dragged down: a slower tempo. The BPM it took."""
    r = strip(app, "tempo")
    y0 = r[1] + y_for_bpm(tempo_points(app)[0]["bpm"], r[3])
    d = min(14, r[1] + r[3] - 2 - y0)
    assert d >= 4, f"room to drag down in a tempo lane {r[3]} px tall"
    app.drag((r[0] + 1, y0), (r[0] + 1, y0 + d))
    return app.wait(lambda: (lambda b: b if b < 119 else None)(tempo_points(app)[0]["bpm"]), "a slower tempo")


@test(project=PLAIN, covers=["TS-2", "Time-stretch / pitch"])
def stretch_to_length_in_the_time_and_pitch_menu_makes_the_clip_that_long(app):
    """A1's Time & Pitch > Stretch to Length: 4 seconds typed over the clip make it 4 s long, drawn
    that wide, at the ratio that gives it; one undo puts the clip back."""
    app.snap_off()
    a1 = app.clip("A1")
    p0 = app.props(a1["id"])
    select(app, a1)
    app.context_menu(*body(a1), "Time & Pitch", "Stretch to Length")
    type_in_field(app, "4", "Stretch to seconds")
    p1 = app.wait(lambda: (lambda p: p if abs(p["lengthSec"] - p0["lengthSec"]) > 0.01 else None)(app.props(a1["id"])),
                  "the clip stretched")
    assert near(p1["lengthSec"], 4.0, 0.002), f"4 s asked, the clip is {p1['lengthSec']:.4f} s long"
    want_ratio = p0.get("stretchRatio", 1.0) * 4.0 / p0["lengthSec"]
    assert near(p1["stretchRatio"], want_ratio, 1e-3), f"ratio {p1['stretchRatio']:.4f}, expected {want_ratio:.4f}"
    drawn = app.clip("A1")["rect"][2]
    assert near(drawn, span_px(app, p1["startSec"], p1["lengthSec"]), 2), f"drawn {drawn:.1f} px wide for 4 s"
    app.key("cmd+z")
    p2 = app.wait(lambda: (lambda p: p if abs(p["lengthSec"] - p0["lengthSec"]) < 1e-6 else None)(app.props(a1["id"])),
                  "one undo: the clip as long as it was")
    assert p2.get("stretchRatio", 1.0) == p0.get("stretchRatio", 1.0), f"ratio back: {p2.get('stretchRatio')}"


@test(project=PLAIN, covers=["TS-2", "Time-stretch / pitch"])
def stretch_to_tempo_needs_the_clips_own_tempo_and_then_stretches_from_it_to_the_target(app):
    """A1 has no tempo of its own: Stretch to Tempo says so. Clip Tempo 100 typed, Stretch to Tempo
    60 typed: the ratio is 100 / 60 and the clip that much longer; one undo puts it back."""
    app.snap_off()
    a1 = app.clip("A1")
    p0 = app.props(a1["id"])
    select(app, a1)
    app.right_click(*body(a1))
    sub = app.wait(lambda: app.find_menu_item("Time & Pitch"), "the Time & Pitch item")
    app.click(*centre(sub["frame"]))
    names = app.wait(lambda: [n for n in app.menu_items() if (n or "").startswith("Stretch to Tempo")], "the submenu")
    assert names == ["Stretch to Tempo - set Clip Tempo first"], f"refused until the tempo is known: {names}"
    app.key("escape")
    app.key("escape")
    app.wait(lambda: not app.menu_items(), "the menu closed")
    app.context_menu(*body(a1), "Time & Pitch", "Clip Tempo: not known")
    type_in_field(app, "100", "Clip BPM")
    app.wait(lambda: app.props(a1["id"]).get("clipTempo") == 100.0, f"Clip Tempo 100: {app.props(a1['id']).get('clipTempo')}")
    app.context_menu(*body(a1), "Time & Pitch", "Stretch to Tempo")
    type_in_field(app, "60", "Stretch to BPM")
    p1 = app.wait(lambda: (lambda p: p if abs(p.get("stretchRatio", 1.0) - 1.0) > 0.01 else None)(app.props(a1["id"])),
                  "the clip stretched")
    assert near(p1["stretchRatio"], 100.0 / 60.0, 1e-3), f"ratio {p1['stretchRatio']:.4f}, expected {100 / 60:.4f}"
    assert near(p1["lengthSec"], p0["lengthSec"] * 100.0 / 60.0, 0.002), \
        f"{p0['lengthSec']:.3f} s -> {p1['lengthSec']:.3f} s, expected {p0['lengthSec'] * 100 / 60:.3f}"
    app.key("cmd+z")
    app.wait(lambda: abs(app.props(a1["id"]).get("stretchRatio", 1.0) - 1.0) < 1e-9, "one undo: the ratio back to 1")


@test(project=COMPS, covers=["A comp follows the project tempo"])
def a_comp_with_follow_tempo_on_keeps_its_beats_when_the_tempo_slows(app):
    """The comp result's Follow Tempo, then the tempo lane's first point dragged down: the comp
    stays as many beats long, so its region lasts 120 / bpm times as long; one undo puts both back."""
    app.snap_off()
    comp = follow_tempo_on_the_comp(app)
    p0 = app.props(comp["id"])
    bpm = drag_the_first_tempo_point_down(app)
    want = p0["loopLengthSec"] * 120.0 / bpm
    p1 = app.wait(lambda: (lambda p: p if near(p["loopLengthSec"], want, 0.003) else None)(app.props(comp["id"])),
                  f"the region {want:.3f} s long at {bpm:.1f} BPM")
    assert near(p1["startSec"], p0["startSec"], 1e-6), f"its start did not move: {p1['startSec']}"
    drawn = comp_result(app)["rect"][2]
    assert near(drawn, span_px(app, p1["startSec"], p1["loopLengthSec"]), 3), f"drawn {drawn:.1f} px for {p1['loopLengthSec']:.3f} s"
    app.key("cmd+z")
    app.wait(lambda: tempo_points(app)[0]["bpm"] == 120.0, "one undo: 120 BPM")
    app.wait(lambda: near(app.props(comp["id"])["loopLengthSec"], p0["loopLengthSec"], 1e-6), "and the region as long as it was")
    app.context_menu(*inside(comp_result(app)["rect"], 0.25, 0.85), "Follow Tempo")
    app.wait(lambda: not app.props(comp["id"]).get("followTempo"), "Follow Tempo off again")
    bpm2 = drag_the_first_tempo_point_down(app)
    app.wait(lambda: abs(tempo_points(app)[0]["bpm"] - bpm2) < 1e-9, f"slower again, {bpm2:.1f} BPM")
    assert near(app.props(comp["id"])["loopLengthSec"], p0["loopLengthSec"], 1e-6), \
        f"switched off, the region stays {p0['loopLengthSec']:.3f} s: {app.props(comp['id'])['loopLengthSec']}"


@test(project=COMPS, covers=["Follow tempo reaches comps and takes"])
def each_take_of_a_following_comp_is_stretched_by_its_own_span_and_the_splice_map_moves(app):
    """Follow Tempo on the comp, the tempo slowed: both takes follow too, stretched 120 / bpm times
    (their windows scaled by it), the comp's splice map reaching the end of the longer region."""
    app.snap_off()
    comp = follow_tempo_on_the_comp(app)
    cg = comp["id"]
    takes = app.props(cg)["takes"]
    before = {t: app.props(t) for t in takes}
    seg0 = comp_segments(app, cg)
    bpm = drag_the_first_tempo_point_down(app)
    factor = 120.0 / bpm
    app.wait(lambda: near(app.props(cg)["loopLengthSec"], 2.5 * factor, 0.003), f"the region {2.5 * factor:.3f} s")
    for t in takes:
        now, was = app.props(t), before[t]
        assert now.get("followTempo"), f"{was['name']} follows with its comp: {now.get('followTempo')}"
        assert near(now["stretchRatio"], factor, 0.02), f"{was['name']} stretched {now['stretchRatio']:.3f}, expected {factor:.3f}"
        assert near(now["lengthSec"], was["lengthSec"] * factor, 0.004), \
            f"{was['name']} {was['lengthSec']:.3f} s -> {now['lengthSec']:.3f} s, expected {was['lengthSec'] * factor:.3f}"
        assert near(now["takeSlideSec"], was["takeSlideSec"] * factor, 0.004), \
            f"{was['name']} slid {was['takeSlideSec']:.3f} s -> {now['takeSlideSec']:.3f} s, expected {was['takeSlideSec'] * factor:.3f}"
    seg1 = comp_segments(app, cg)
    assert len(seg1) == len(seg0), f"the splice map is still there: {seg0} -> {seg1}"
    end = app.props(cg)["startSec"] + app.props(cg)["loopLengthSec"]
    assert near(seg1[-1][2], end, 0.006), f"the splice map reaches the region's end {end:.3f} s: {seg1}"
    assert seg1[-1][2] > seg0[-1][2] + 0.1, f"and moved with the region: {seg0} -> {seg1}"
    app.key("cmd+z")
    app.wait(lambda: all(near(app.props(t)["lengthSec"], before[t]["lengthSec"], 1e-6) for t in takes),
             "one undo: both takes as long as they were")
