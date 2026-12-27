"""The timeline: the marker lane, snapping, the tempo map and its lane, the ruler's meter and the
zoom -- reached through the painted strips (their rectangles from the probe), the keys and the
menus, and checked in the root box, the clips' boxes and the transport."""

import os
import re
import time

from harness import Failure, centre, saved_boxes, seconds_at_beat, test, until

PLAIN = "audio-plain.zproj"
TEMPO_METER = "tempo-meter.zproj"

# arrangement_lanes::MIN_BPM / MAX_BPM: the tempo lane's range, bottom to top.
MIN_BPM, MAX_BPM = 40.0, 240.0
# view_state::BASE_PIXELS_PER_BEAT: pixels a beat at zoom 1.
BASE_PPB = 28.0
# A pause longer than a double click, so two clicks stay two single clicks (an input timing).
CLICK_APART = 0.7


def root(app):
    return app.boxes("Root")[0]["props"]


def ppb(app):
    return app.state()["view"]["pixels_per_beat"]


def strip(app, name):
    """A strip of the arrangement on screen: "ruler", "tempo", "markers", "lanes"."""
    r = app.scene()["arrangement"].get(name)
    assert r, f"the {name} strip is on screen: {app.scene()['arrangement'].get(name)!r}"
    return r


def at_beat(app, rect, beat):
    """Screen x of a beat in a strip that starts at beat 0 (the view unscrolled)."""
    return rect[0] + beat * ppb(app)


def unscrolled(app):
    """audio-plain's A1 starts at 0 s: its left edge is the lanes' left edge when nothing is scrolled,
    which every beat-to-x conversion here relies on."""
    lanes = strip(app, "lanes")
    x = app.clip("A1")["rect"][0]
    assert abs(x - lanes[0]) <= 2, f"the view starts at 0 s: A1 at x {x}, the lanes at {lanes[0]}"


def markers(app):
    return root(app).get("markers", [])


def shown_markers(app):
    """The marker lane on screen, shown through View > Markers when a setting put it away."""
    if not app.scene()["arrangement"].get("markers"):
        app.menu("View", "Markers")
        app.wait(lambda: app.scene()["arrangement"].get("markers"), "the marker lane shown")
    return strip(app, "markers")


def position(app):
    return app.transport()["position"]


def bars_readout(app):
    """The transport's position read-out (`001:1:000  |  00:00.000`)."""
    return next((e["value"] for e in app.ax() if e["role"] == "AXStaticText"
                 and re.match(r"\d{3}:\d+:\d{3}", e["value"] or "")), None)


def y_for_bpm(bpm, h):
    """Where a tempo is drawn in a tempo lane h tall (arrangement_lanes::y_for_bpm)."""
    t = (min(max(bpm, MIN_BPM), MAX_BPM) - MIN_BPM) / (MAX_BPM - MIN_BPM)
    return round((1.0 - t) * (h - 1.0))


def bpm_for_y(y, h):
    t = 1.0 - y / max(h - 1.0, 1.0)
    return min(max(MIN_BPM + t * (MAX_BPM - MIN_BPM), MIN_BPM), MAX_BPM)


def tempo_points(app):
    return root(app)["tempoPoints"]




# --- Markers / regions -------------------------------------------------------------------------


@test(project=PLAIN, covers=["Markers / regions"])
def view_markers_puts_the_marker_lane_away_and_back(app):
    """View > Markers hides the lane under the ruler, and brings it back."""
    m = shown_markers(app)
    t0 = strip(app, "tempo")
    assert t0[1] >= m[1] + m[3] - 1, f"the tempo lane {t0} under the marker lane {m}"
    # The probe keeps naming a hidden lane's last place, so what a person sees is checked: the
    # tempo lane moves up into the marker lane's room, right under the ruler.
    ruler = strip(app, "ruler")
    app.menu("View", "Markers")
    app.wait(lambda: abs(strip(app, "tempo")[1] - (ruler[1] + ruler[3])) <= 1,
             f"the marker lane hidden: the tempo lane right under the ruler {ruler} "
             f"(tempo lane now {strip(app, 'tempo')}, was {t0})")
    app.menu("View", "Markers")
    app.wait(lambda: strip(app, "tempo") == t0, f"the marker lane shown again: the tempo lane back at {t0}")


@test(project=PLAIN, covers=["Markers / regions"])
def a_shift_click_adds_a_marker_and_next_marker_goes_there(app):
    """⇧-click on the marker lane adds a marker on the grid there; ⌥→ from the start lands on it;
    ⇧-click on its flag removes it."""
    unscrolled(app)
    m = shown_markers(app)
    x = at_beat(app, m, 4)  # 2 s at 120 BPM
    app.modclick(x, m[1] + m[3] / 2, "shift")
    added = app.wait(lambda: markers(app), "a marker added")
    assert len(added) == 1 and abs(added[0]["startSec"] - 2.0) < 1e-6, f"one marker at 2 s: {added}"
    assert not added[0].get("lengthSec"), f"a point marker, not a region: {added[0]}"
    app.key("home")
    app.wait(lambda: position(app) == 0, "the playhead at the start")
    app.key("alt+right")
    app.wait(lambda: abs(position(app) - 2.0) < 1e-3, "Next Marker moved the playhead to 2 s")
    app.modclick(x, m[1] + m[3] / 2, "shift")
    app.wait(lambda: not markers(app), "⇧-click on its flag removed it")


@test(project=TEMPO_METER, covers=["Markers / regions"])
def next_and_previous_marker_step_through_the_projects_markers(app):
    """⌥→ and ⌥← walk the playhead over tempo-meter's Verse (1 s) and Chorus (4 s)."""
    starts = [mk["startSec"] for mk in markers(app)]
    assert starts == [1.0, 4.0], f"Verse and Chorus: {markers(app)}"
    app.key("home")
    app.wait(lambda: position(app) == 0, "at the start")
    for want in (1.0, 4.0):
        app.key("alt+right")
        app.wait(lambda: abs(position(app) - want) < 1e-3, f"Next Marker at {want} s")
    app.key("alt+left")
    app.wait(lambda: abs(position(app) - 1.0) < 1e-3, "Previous Marker back at 1 s")


@test(project=PLAIN, covers=["Markers / regions"])
def a_drag_on_the_marker_lane_draws_a_region_and_its_menu_loops_it(app):
    """A drag over empty marker lane from 1 s to 3 s makes a region; its Loop this Region loops the
    transport over it."""
    unscrolled(app)
    m = shown_markers(app)
    y = m[1] + m[3] / 2
    app.drag((at_beat(app, m, 2), y), (at_beat(app, m, 6), y))
    region = app.wait(lambda: markers(app), "a region drawn")[0]
    assert abs(region["startSec"] - 1.0) < 1e-6 and abs(region["lengthSec"] - 2.0) < 1e-6, \
        f"from 1 s, 2 s long: {region}"
    app.context_menu(at_beat(app, m, 4), y, "Loop this Region")
    t = app.wait(lambda: (lambda t: t if t["loop"] else None)(app.transport()), "the loop on")
    assert abs(t["loop_start"] - 1.0) < 1e-3 and abs(t["loop_end"] - 3.0) < 1e-3, \
        f"looping 1..3 s: {t['loop_start']}..{t['loop_end']}"
    app.key("cmd+z")
    app.wait(lambda: not markers(app), "undo took the region back")


@test(project=PLAIN, covers=["Markers / regions", "In-place editing"])
def add_marker_here_and_a_click_on_its_name_renames_it(app):
    """Right-click > Add Marker Here adds a marker there; a click on the selected marker's name opens
    a field over it, and the name typed is kept."""
    unscrolled(app)
    m = shown_markers(app)
    x = at_beat(app, m, 6)  # 3 s
    app.context_menu(x, m[1] + m[3] / 2, "Add Marker Here")
    added = app.wait(lambda: markers(app), "a marker added")[0]
    assert abs(added["startSec"] - 3.0) < 1e-6, f"at 3 s: {added}"
    name_at = (x + 16, m[1] + 7)
    # The new marker is selected: a click on its name names it. Once more after a pause if the
    # first only selected it.
    app.click(*name_at)
    if not until(lambda: app.focused_field(), 3.0, 0.3):
        time.sleep(CLICK_APART)
        app.click(*name_at)
    app.wait(lambda: app.focused_field(), "the marker's name field", 8)
    app.type("Bridge")
    app.key("return")
    app.wait(lambda: [mk["name"] for mk in markers(app)] == ["Bridge"], "the marker named Bridge")
    assert abs(markers(app)[0]["startSec"] - 3.0) < 1e-6, f"and not moved: {markers(app)}"


# --- Snapping / quantize -----------------------------------------------------------------------


def snap_on(app, on=True):
    if app.state()["view"]["snap"] != on:
        app.button("Snap to Grid")
    app.wait(lambda: app.state()["view"]["snap"] == on, f"snap {'on' if on else 'off'}")


def start_of(app, clip_id):
    return app.props(clip_id).get("startSec", 0.0)


def on_beat(seconds, tempo, tol=1e-6):
    beats = seconds * tempo / 60.0
    return abs(beats - round(beats)) < tol


@test(project=PLAIN, covers=["Snapping / quantize"])
def snap_toggles_from_the_toolbar_and_its_key(app):
    """The toolbar's Snap to Grid and ⇧⌘G each flip the snap."""
    before = app.state()["view"]["snap"]
    app.button("Snap to Grid")
    app.wait(lambda: app.state()["view"]["snap"] != before, f"the button flipped snap from {before}")
    app.key("cmd+shift+g")
    app.wait(lambda: app.state()["view"]["snap"] == before, "⇧⌘G flipped it back")


@test(project=PLAIN, covers=["Snapping / quantize"])
def a_clip_dragged_with_snap_on_lands_on_the_grid_or_an_edge(app):
    """With snap on, A2 dragged 40 px (off any beat) starts on a beat, or puts an edge on another
    clip's edge."""
    snap_on(app)
    c = app.clip("A2")
    before = start_of(app, c["id"])
    a = centre(c["rect"])
    a = (a[0], c["rect"][1] + c["rect"][3] * 0.85)
    app.drag(a, (a[0] + 40, a[1]))
    after = app.wait(lambda: (lambda s: s if s != before else None)(start_of(app, c["id"])), "A2 moved")
    length = app.props(c["id"])["lengthSec"]
    tempo = app.transport()["tempo"]
    edges = {0.0}
    for b in app.boxes("AudioClip"):
        if b["id"] != c["id"]:
            p = b["props"]
            edges |= {p["startSec"], p["startSec"] + p["lengthSec"]}
    on_edge = any(abs(after - e) < 1e-6 or abs(after + length - e) < 1e-6 for e in edges)
    assert on_beat(after, tempo) or on_beat(after + length, tempo) or on_edge, \
        f"A2 at {after} s ({after * tempo / 60:.4f} beats) is on no beat and no edge of {sorted(edges)}"


@test(project=PLAIN, covers=["Snapping / quantize"])
def quantize_starts_puts_a_clip_off_the_grid_back_on_it(app):
    """A2 dragged 20 px with snap off sits between beats; Edit > Quantize Starts to Grid moves it to
    the nearest beat; ⌘Z takes it back."""
    snap_on(app, False)
    c = app.clip("A2")
    before = start_of(app, c["id"])
    a = (c["rect"][0] + c["rect"][2] / 2, c["rect"][1] + c["rect"][3] * 0.85)
    app.drag(a, (a[0] + 20, a[1]))
    off = app.wait(lambda: (lambda s: s if s != before else None)(start_of(app, c["id"])), "A2 moved")
    tempo = app.transport()["tempo"]
    assert not on_beat(off, tempo, 0.05), f"A2 off the grid at {off} s"
    snap_on(app)
    app.wait(lambda: app.state()["view"]["selected_clips"] == [c["id"]], "A2 selected by the drag")
    app.menu("Edit", "Quantize Starts to Grid")
    q = app.wait(lambda: (lambda s: s if s != off else None)(start_of(app, c["id"])), "A2 quantized")
    assert on_beat(q, tempo), f"on a beat: {q} s"
    assert abs(q - off) <= 30.0 / tempo + 1e-6, f"the nearest beat: {off} -> {q}"
    app.key("cmd+z")
    app.wait(lambda: abs(start_of(app, c["id"]) - off) < 1e-6, "undo put A2 back off the grid")


@test(project=PLAIN, covers=["Snapping / quantize"])
def a_click_on_the_tempo_lane_snaps_to_the_grid_and_not_to_a_clip_edge(app):
    """With snap on, a click in the tempo lane just beside a clip edge that is off the beat locates
    the playhead on the nearest beat: the lane snaps to the grid only (C++ timelineSampleForX)."""
    unscrolled(app)
    snap_on(app)
    tempo = app.transport()["tempo"]
    edges = []
    for b in app.boxes("AudioClip"):
        p = b["props"]
        edges += [p["startSec"], p["startSec"] + p["lengthSec"]]
    beats = [(e * tempo / 60.0) for e in edges]
    off = [b for b in beats if 0.15 < abs(b - round(b)) < 0.5 and b > 0.5]
    assert off, f"a clip edge off the beat in the project: {beats}"
    beat = off[0]
    r = strip(app, "tempo")
    # A pixel left of the edge, so it is the nearest edge and still on the beat's side of the grid.
    app.click(at_beat(app, r, beat), r[1] + r[3] - 3)
    want = round(beat) * 60.0 / tempo
    pos = app.wait(lambda: (lambda p: p if p > 0 else None)(app.transport()["position"]), "the playhead moved")
    assert abs(pos - want) <= 1e-3, f"on the beat {round(beat)} ({want} s), not the edge at {beat:.3f} beats: {pos} s"


# --- The tempo map -----------------------------------------------------------------------------


@test(project=TEMPO_METER, covers=["TempoMap", "Wired into Transport + UI"])
def next_bar_lands_where_the_ramped_tempo_puts_each_bar(app):
    """In tempo-meter (100 -> 140 BPM ramp, then down to 90), → steps the playhead to bars 2, 3
    and 4 at the times the ramps give, not at a constant tempo's."""
    points = tempo_points(app)
    assert len(points) >= 2 and points[0].get("ramp"), f"a ramped map: {points}"
    app.key("home")
    app.wait(lambda: position(app) == 0, "at the start")
    for beat in (4.0, 8.0, 12.0):
        want = seconds_at_beat(points, beat)
        flat = beat * 60.0 / points[0]["bpm"]
        app.key("right")
        got = until(lambda: (lambda p: p if abs(p - want) < 2e-3 else None)(position(app)), 5)
        if got is None:
            # Known app defect (2026-10-24): from 0 Next Bar lands at 2.1879 s, a hair before
            # beat 4, the read-out says 001:4:959, and every further Next Bar stays there.
            raise Failure(f"Next Bar to beat {beat} should land at {want:.4f} s; the playhead is at "
                          f"{position(app):.6f} s, read-out {bars_readout(app)!r} (a constant tempo "
                          f"would say {flat:.4f} s)")
        assert abs(got - flat) > 0.05, f"the ramp moved the bar: {got} vs {flat}"


@test(project=PLAIN, covers=["Tempo lane", "Wired into Transport + UI", "Box-backed tempo curve"])
def the_tempo_anchor_dragged_up_speeds_up_the_song(app):
    """The start point dragged up in the tempo lane raises the tempo; the transport plays at it and
    A2 (fixed at 1.5 s) is drawn at the beat 1.5 s now is. ⌘Z gives 120 back."""
    unscrolled(app)
    r = strip(app, "tempo")
    h = r[3]
    y0 = y_for_bpm(120.0, h)
    d = min(10, y0 - 1)
    assert d >= 3, f"room to drag in a tempo lane {h} px tall"
    app.drag((r[0] + 1, r[1] + y0), (r[0] + 1, r[1] + y0 - d))
    want = bpm_for_y(y0 - d, h)
    bpm = app.wait(lambda: (lambda b: b if b > 121 else None)(tempo_points(app)[0]["bpm"]), "the tempo raised")
    assert abs(bpm - want) < 3, f"the point where it was dropped: {bpm} BPM, the lane says {want:.1f}"
    app.wait(lambda: abs(app.transport()["tempo"] - bpm) < 0.01, f"the transport at {bpm} BPM")
    lanes = strip(app, "lanes")
    expect = lanes[0] + 1.5 * bpm / 60.0 * ppb(app)
    app.wait(lambda: abs(app.clip("A2")["rect"][0] - expect) <= 2,
             f"A2 drawn at 1.5 s = {1.5 * bpm / 60:.3f} beats, x {expect:.1f}")
    assert abs(app.props(app.clip("A2")["id"])["startSec"] - 1.5) < 1e-9, "A2 keeps its time"
    app.key("cmd+z")
    app.wait(lambda: tempo_points(app)[0]["bpm"] == 120.0, "one undo: 120 BPM again")
    app.wait(lambda: abs(app.transport()["tempo"] - 120.0) < 0.01, "and the transport follows")


@test(project=PLAIN, covers=["Tempo lane", "Box-backed tempo curve"])
def shift_click_adds_a_tempo_point_and_removes_it_and_a_double_click_ramps(app):
    """⇧-click on the tempo lane adds a point holding the tempo there; ⇧-click on it removes it; a
    double click on empty lane adds a ramp point."""
    unscrolled(app)
    r = strip(app, "tempo")
    x8 = at_beat(app, r, 8)
    app.modclick(x8, r[1] + r[3] / 2, "shift")
    pts = app.wait(lambda: (lambda p: p if len(p) == 2 else None)(tempo_points(app)), "a second point")
    assert pts[1]["beat"] == 8.0 and pts[1]["bpm"] == 120.0, f"at beat 8, holding 120 BPM: {pts[1]}"
    app.modclick(x8, r[1] + y_for_bpm(120.0, r[3]), "shift")
    app.wait(lambda: len(tempo_points(app)) == 1, "⇧-click on the point removed it")
    app.double_click(at_beat(app, r, 4), r[1] + 4)
    pts = app.wait(lambda: (lambda p: p if len(p) == 2 else None)(tempo_points(app)), "a double click added one")
    assert pts[1]["beat"] == 4.0 and pts[1].get("ramp"), f"a ramp point at beat 4: {pts[1]}"


@test(project=PLAIN, covers=["Box-backed tempo curve"])
def a_tempo_point_is_one_undo_step_and_is_saved(app):
    """A point added in the lane goes with ⌘Z, comes back with ⇧⌘Z, and is in the saved project."""
    unscrolled(app)
    r = strip(app, "tempo")
    app.modclick(at_beat(app, r, 8), r[1] + r[3] / 2, "shift")
    app.wait(lambda: len(tempo_points(app)) == 2, "a point added")
    app.key("cmd+z")
    app.wait(lambda: len(tempo_points(app)) == 1, "undone")
    app.key("cmd+shift+z")
    app.wait(lambda: len(tempo_points(app)) == 2, "redone")
    target = os.path.join(app.workdir, "saved", "tempo.zproj")
    os.makedirs(os.path.dirname(target), exist_ok=True)
    app.menu("File", "Save As...")
    app.choose_path(target)
    app.wait(lambda: os.path.isfile(os.path.join(target, "project.json")), f"{target} written")
    app.wait(lambda: not app.state()["dirty"], "saved")
    saved = saved_boxes(target, "Root")[0]["props"]["tempoPoints"]
    assert [p["beat"] for p in saved] == [0.0, 8.0], f"both points saved: {saved}"


@test(project=PLAIN, covers=["Box-backed tempo curve", "TempoMap"])
def the_tempo_map_editor_adds_a_change_a_bar_on(app):
    """View > Tempo Map Editor... shows the table; + Add tempo change adds a point a bar past the last."""
    app.menu("View", "Tempo Map Editor...")
    app.wait(lambda: "tempoTable" in app.state()["shown"], "the tempo map panel shown")
    app.wait_for("AXButton", "+ Add tempo change")
    app.button("+ Add tempo change")
    pts = app.wait(lambda: (lambda p: p if len(p) == 2 else None)(tempo_points(app)), "a change added")
    assert pts[1]["beat"] == 4.0, f"a 4/4 bar past the start: {pts}"
    app.key("cmd+z")
    app.wait(lambda: len(tempo_points(app)) == 1, "one undo step")


@test(project=PLAIN, covers=["Wired into Transport + UI", "TempoMap"])
def a_meter_set_on_the_ruler_moves_the_bar_lines_the_playhead_steps_to(app):
    """A double click on bar 3 of the ruler, 3/4 from its menu: → then steps 2 s, 4 s, 5.5 s, 7 s."""
    unscrolled(app)
    r = strip(app, "ruler")
    app.double_click(at_beat(app, r, 9), r[1] + 5)  # inside bar 3 (beats 8..12)
    item = app.wait(lambda: app.find_menu_item("3/4"), "bar 3's meter menu")
    app.click(*centre(item["frame"]))
    app.wait(lambda: {"bar": 2, "num": 3, "den": 4} in [
        {k: p[k] for k in ("bar", "num", "den")} for p in root(app)["meterPoints"]],
        "3/4 from bar 3")
    app.key("home")
    app.wait(lambda: position(app) == 0, "at the start")
    for want in (2.0, 4.0, 5.5, 7.0):
        app.key("right")
        app.wait(lambda: abs(position(app) - want) < 1e-3, f"the next bar line at {want} s")


# --- Zoom --------------------------------------------------------------------------------------


@test(project=PLAIN, covers=["Resize + zoom"])
def horizontal_zoom_from_the_menu_the_keys_and_the_toolbar(app):
    """View > Zoom > Zoom In (Horizontal), ⌘←, the toolbar's Zoom In and Reset Zoom scale the beat
    by 1.25 a step, and the clips are drawn at the new scale."""
    p0 = ppb(app)
    app.menu("View", "Zoom", "Zoom In (Horizontal)")
    app.wait(lambda: abs(ppb(app) - p0 * 1.25) < 1e-6, f"{p0} px a beat x 1.25")
    w = app.clip("A2")["rect"][2]
    assert abs(w - 2 * ppb(app)) <= 2, f"A2 (2 beats) drawn {w} px wide at {ppb(app)} px a beat"
    app.key("cmd+left")
    app.wait(lambda: abs(ppb(app) - p0) < 1e-6, "⌘← zoomed back out")
    app.key("cmd+right")
    app.wait(lambda: abs(ppb(app) - p0 * 1.25) < 1e-6, "⌘→ zoomed in")
    app.button("Zoom In (Horizontal)")
    app.wait(lambda: abs(ppb(app) - p0 * 1.5625) < 1e-6, "the toolbar's Zoom In once more")
    app.menu("View", "Zoom", "Reset Zoom")
    app.wait(lambda: abs(ppb(app) - BASE_PPB) < 1e-6, f"Reset Zoom: {BASE_PPB} px a beat")


@test(project=PLAIN, covers=["Resize + zoom"])
def vertical_zoom_scales_every_track(app):
    """⌘↑ makes every lane 1.25 x taller, ⌘↓ shorter again; View > Zoom > Reset Zoom puts 84 px back."""
    names = ("Tone A", "Tone B", "Muted")
    h0 = {n: app.track(n)["header"][3] for n in names}
    app.key("cmd+up")
    app.wait(lambda: all(abs(app.track(n)["header"][3] - round(h0[n] * 1.25)) <= 1 for n in names),
             f"every lane 1.25 x {h0}")
    stored = app.track_box("Tone A")["props"]["heightPx"]
    assert stored == 84, f"a zoom is the view's, the track keeps {stored}"
    app.key("cmd+down")
    app.wait(lambda: all(abs(app.track(n)["header"][3] - h0[n]) <= 1 for n in names), "⌘↓ back")
    app.menu("View", "Zoom", "Zoom In (Vertical)")
    app.wait(lambda: app.track("Tone A")["header"][3] > h0["Tone A"] + 10, "the menu's Zoom In (Vertical)")
    app.menu("View", "Zoom", "Reset Zoom")
    app.wait(lambda: all(abs(app.track(n)["header"][3] - 84) <= 1 for n in names), "Reset Zoom: 84 px")
