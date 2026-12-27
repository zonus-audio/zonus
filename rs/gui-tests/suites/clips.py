"""Clips on the timeline and the smart tool: select, move, trim, fades, the clip commands."""

import math

from harness import inside, test

PLAIN = "audio-plain.zproj"


def start_of(app, clip_id):
    return app.props(clip_id).get("startSec", 0.0)


def body(c):
    """Low in a clip's body: the middle may be its gain line, the top its fades and name."""
    return inside(c["rect"], 0.5, 0.85)


@test(project=PLAIN, covers=["Clips on the timeline + waveform, sample-accurate playback"])
def the_projects_clips_are_drawn_on_their_tracks(app):
    """Opening audio-plain shows its tracks and their clips inside their lanes."""
    rows = app.tracks()
    assert [r["name"] for r in rows][:3] == ["Tone A", "Tone B", "Muted"], [r["name"] for r in rows]
    clips = app.clips()
    assert clips, "clips on screen"
    lanes = app.scene()["arrangement"]["lanes"]
    for c in clips:
        x, y, w, h = c["rect"]
        assert lanes[1] - 1 <= y and y + h <= lanes[1] + lanes[3] + 1, f"{c['name']} inside the lanes: {c['rect']} {lanes}"


@test(project=PLAIN, covers=["Move & trim"])
def a_click_selects_a_clip(app):
    """A click on a clip's body selects it, and only it."""
    c = app.clip("A2")
    app.click(*body(c))
    app.wait(lambda: app.state()["view"]["selected_clips"] == [c["id"]], "A2 alone selected")


@test(project=PLAIN, covers=["Move & trim"])
def a_clip_dragged_moves_and_one_undo_takes_it_back(app):
    """A clip dragged 80 px later starts later; ⌘Z puts it back in one step."""
    if app.state()["view"]["snap"]:
        app.button("Snap to Grid")
    app.wait(lambda: not app.state()["view"]["snap"], "snap off")
    c = app.clip("A2")
    before = start_of(app, c["id"])
    a = body(c)
    app.drag(a, (a[0] + 80, a[1]))
    after = app.wait(lambda: (lambda s: s if s > before else None)(start_of(app, c["id"])), "A2 moved later")
    ppb = app.state()["view"]["pixels_per_beat"]
    tempo = app.transport()["tempo"]
    expected = 80 / ppb * 60 / tempo
    assert abs((after - before) - expected) < 0.05, f"moved {after - before:.3f} s, expected {expected:.3f} s"
    app.key("cmd+z")
    app.wait(lambda: abs(start_of(app, c["id"]) - before) < 1e-6, "undo put A2 back")


# --- shared by the clip and comp suites ------------------------------------------------------



def px_per_second(app):
    """The timeline's scale now, for a project of one tempo."""
    return app.state()["view"]["pixels_per_beat"] * app.transport()["tempo"] / 60.0


def lanes_x(app, seconds):
    """The screen x of a time in the lanes, as a project opens (scrolled to its start)."""
    return app.scene()["arrangement"]["lanes"][0] + seconds * px_per_second(app)


def locate(app, seconds):
    """A click on the ruler at a time: the playhead there. Snap off first, or it lands on the grid.
    The position the transport took, in seconds."""
    ruler = app.scene()["arrangement"]["ruler"]
    tol = 2.0 / px_per_second(app)
    app.click(ruler[0] + seconds * px_per_second(app), ruler[1] + ruler[3] * 0.7)
    return app.wait(lambda: (lambda p: p if abs(p - seconds) <= tol else None)(app.transport()["position"]),
                    f"the playhead at {seconds} s (within {tol:.3f} s)")


def clip_by_id(app, clip_id):
    found = [c for c in app.clips() if c["id"] == clip_id]
    assert found, f"clip {clip_id} on screen: {[(c['name'], c['id']) for c in app.clips()]}"
    return found[0]


def clips_of(app, track_name):
    """The audio clip ids a track's box lists."""
    return list(app.track_box(track_name).get("props", {}).get("clips", []))


def gain_line_y(rect, gain=1.0):
    """Where a clip's gain line is drawn (clip_hit::gain_line_y): under the fade strip, +12 dB at
    the top of its band, -24 dB at the bottom."""
    x, y, w, h = rect
    u_top = y + min(20, int(h / 2))
    u_bot = max(u_top + 1, y + h)
    db = max(20 * math.log10(gain), -24.0) if gain > 0 else -24.0
    frac = min(max((12.0 - db) / 36.0, 0.0), 1.0)
    return u_top + int(frac * (u_bot - u_top))


def near(a, b, tol):
    return a is not None and abs(a - b) <= tol


# --- move, trim, fades, gain -----------------------------------------------------------------

@test(project=PLAIN, covers=["Move & trim"])
def the_right_edge_dragged_in_trims_the_clip_shorter(app):
    """A2's right edge dragged 30 px left shortens it by that much; its start stays."""
    app.snap_off()
    c = app.clip("A2")
    p0 = app.props(c["id"])
    x, y, w, h = c["rect"]
    app.drag((x + w - 2, y + h * 0.7), (x + w - 32, y + h * 0.7))
    cut = 30 / px_per_second(app)
    p1 = app.wait(lambda: (lambda p: p if p["lengthSec"] < p0["lengthSec"] - 0.01 else None)(app.props(c["id"])),
                  "A2 shorter")
    assert near(p1["lengthSec"], p0["lengthSec"] - cut, 3 / px_per_second(app)), f"length {p1['lengthSec']:.3f}, expected {p0['lengthSec'] - cut:.3f}"
    assert near(p1["startSec"], p0["startSec"], 1e-6), f"start moved: {p0['startSec']} -> {p1['startSec']}"


@test(project=PLAIN, covers=["Move & trim"])
def the_left_edge_dragged_in_trims_the_start_and_the_audio_stays_put(app):
    """B1's left edge dragged 30 px right starts it later and deeper into its file: the audio
    stays where it was on the timeline; one undo puts it back."""
    app.snap_off()
    c = app.clip("B1")
    p0 = app.props(c["id"])
    x, y, w, h = c["rect"]
    app.drag((x + 2, y + h * 0.7), (x + 32, y + h * 0.7))
    p1 = app.wait(lambda: (lambda p: p if p["startSec"] > p0["startSec"] + 0.01 else None)(app.props(c["id"])),
                  "B1 starts later")
    moved = p1["startSec"] - p0["startSec"]
    assert near(moved, 30 / px_per_second(app), 3 / px_per_second(app)), f"start moved {moved:.3f} s for 30 px"
    assert near(p1["offsetSec"] - p0["offsetSec"], moved, 1e-3), f"offset {p0['offsetSec']} -> {p1['offsetSec']}, start moved {moved}"
    assert near(p1["lengthSec"], p0["lengthSec"] - moved, 1e-3), f"length {p0['lengthSec']} -> {p1['lengthSec']}"
    app.key("cmd+z")
    app.wait(lambda: near(app.props(c["id"])["startSec"], p0["startSec"], 1e-6), "undo put B1's start back")


@test(project=PLAIN, covers=["Move & trim", "In-lane editing + move clips / takes between **lanes, comps and tracks**"])
def a_clip_dragged_down_moves_to_the_next_track(app):
    """A2 dragged straight down into Tone B's lane leaves Tone A for Tone B at the same time."""
    app.snap_off()
    c = app.clip("A2")
    start = start_of(app, c["id"])
    a = body(c)
    lane = app.track("Tone B")["lane"]
    app.drag(a, (a[0], lane[1] + lane[3] * 0.85))
    app.wait(lambda: c["id"] in clips_of(app, "Tone B"), "A2 listed on Tone B")
    assert c["id"] not in clips_of(app, "Tone A"), f"A2 left Tone A: {clips_of(app, 'Tone A')}"
    assert near(start_of(app, c["id"]), start, 3 / px_per_second(app)), f"start {start} -> {start_of(app, c['id'])}"


@test(project=PLAIN, covers=["Fades"])
def the_top_corners_drag_a_fade_in_and_a_fade_out(app):
    """A2's upper left corner dragged right draws a fade-in, its upper right one dragged left a
    fade-out, each as long as the drag."""
    app.snap_off()
    c = app.clip("A2")
    x, y, w, h = c["rect"]
    want, tol = 30 / px_per_second(app), 5 / px_per_second(app)
    app.drag((x + 3, y + 5), (x + 33, y + 5))
    fi = app.wait(lambda: app.props(c["id"]).get("fadeInSec", 0) or None, "a fade-in")
    assert near(fi, want, tol), f"fade-in {fi:.3f} s, expected {want:.3f}"
    app.drag((x + w - 3, y + 5), (x + w - 33, y + 5))
    fo = app.wait(lambda: app.props(c["id"]).get("fadeOutSec", 0) or None, "a fade-out")
    assert near(fo, want, tol), f"fade-out {fo:.3f} s, expected {want:.3f}"
    assert near(app.props(c["id"])["fadeInSec"], fi, 1e-6), "the fade-in stayed"


@test(project=PLAIN, covers=["Fades"])
def the_clip_menu_sets_a_fade_shape_and_removes_the_fades(app):
    """A1's menu: Fade In Shape > S-Curve stores the curve; Remove Fades clears both fades."""
    c = app.clip("A1")
    p0 = app.props(c["id"])
    assert p0["fadeInSec"] > 0 and p0["fadeOutSec"] > 0, f"A1 has fades as saved: {p0['fadeInSec']}, {p0['fadeOutSec']}"
    app.context_menu(*body(c), "Fade In Shape", "S-Curve")
    app.wait(lambda: app.props(c["id"]).get("fadeInCurve") == 2, "the fade-in an S-curve (2)")
    assert near(app.props(c["id"])["fadeInSec"], p0["fadeInSec"], 1e-6), "the fade's length kept"
    app.context_menu(*body(c), "Remove Fades")
    p = app.wait(lambda: (lambda p: p if p["fadeInSec"] == 0 and p["fadeOutSec"] == 0 else None)(app.props(c["id"])),
                 "both fades gone")
    assert p["lengthSec"] == p0["lengthSec"], f"the clip kept its length: {p['lengthSec']}"


@test(project=PLAIN, covers=["Auto-crossfade"])
def a_clip_moved_over_its_neighbour_crossfades_the_overlap(app):
    """A2 dragged left over the end of A1: the overlap becomes A1's fade-out and A2's fade-in,
    both marked as a crossfade."""
    app.snap_off()
    a1, a2 = app.clip("A1"), app.clip("A2")
    pps = px_per_second(app)
    a = body(a2)
    app.drag(a, (a[0] - 0.75 * pps, a[1]))
    start = app.wait(lambda: (lambda s: s if s < 1.4 else None)(start_of(app, a2["id"])), "A2 moved over A1")
    end1 = app.props(a1["id"])["startSec"] + app.props(a1["id"])["lengthSec"]
    overlap = end1 - start
    assert overlap > 0.1, f"an overlap: A1 ends {end1:.3f}, A2 starts {start:.3f}"
    p1 = app.wait(lambda: (lambda p: p if p.get("fadeOutXfade") else None)(app.props(a1["id"])), "A1's fade-out a crossfade")
    p2 = app.props(a2["id"])
    assert p2.get("fadeInXfade"), f"A2's fade-in a crossfade: {p2}"
    assert near(p1["fadeOutSec"], overlap, 0.002), f"A1 fade-out {p1['fadeOutSec']:.4f}, overlap {overlap:.4f}"
    assert near(p2["fadeInSec"], overlap, 0.002), f"A2 fade-in {p2['fadeInSec']:.4f}, overlap {overlap:.4f}"


@test(project=PLAIN, covers=["Properties"])
def the_gain_line_dragged_down_lowers_the_clips_gain(app):
    """A2's gain line (0 dB) dragged 20 px down lowers its gain; one undo gives 0 dB back."""
    c = app.clip("A2")
    assert app.props(c["id"])["gain"] == 1.0
    x, y, w, h = c["rect"]
    gy = gain_line_y(c["rect"], 1.0)
    app.drag((x + w * 0.5, gy), (x + w * 0.5, gy + 20))
    g = app.wait(lambda: (lambda g: g if g < 0.95 else None)(app.props(c["id"])["gain"]), "A2's gain lowered")
    assert 0.1 < g < 0.95, f"gain {g:.3f} after 20 px down"
    app.key("cmd+z")
    app.wait(lambda: app.props(c["id"])["gain"] == 1.0, "undo gave 0 dB back")
