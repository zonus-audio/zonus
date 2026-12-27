"""Comping: the take folder under a comp, its take rows, the comp tool's swipe, and the comp result
as a clip of its own (moved, trimmed, split, muted, named, crossfaded); clips made into a comp and
its takes unpacked onto tracks."""

import time

from harness import inside, test
from suites.clips import body, locate, near, px_per_second

COMPS = "comps.zproj"
PLAIN = "audio-plain.zproj"


def grip(comp):
    """Low in the comp result, a quarter in: clear of its segment boundary (comps.zproj switches
    takes at 1.2 s, the middle of its 2.5 s region), which a drag would move instead."""
    return inside(comp["rect"], 0.25, 0.85)


def comp_result(app):
    """The comp result on screen (comps.zproj has one, on Vocal)."""
    found = [c for c in app.clips() if c["kind"] == "Comp"]
    assert found, f"a comp result on screen: {[(c['name'], c['kind']) for c in app.clips()]}"
    return found[0]


def comp_groups(app):
    return app.boxes("CompGroup")


def segments(app, cg):
    """The active comp's segments: [(take, fromSec, toSec)]."""
    p = app.props(cg)
    comp = p["comps"][p.get("activeComp", 0)]
    return [(s["take"], s["fromSec"], s["toSec"]) for s in comp["comp"]]


def triangle(app, comp):
    """The middle of a comp's disclosure triangle (arrangement_folds::comp_disclosure): 12 px after
    its fade-in on the header strip, 18 x 16, for an arrangement scrolled to its start."""
    x, y, _, _ = comp["rect"]
    fade = app.props(comp["id"]).get("fadeInSec", 0.0) * px_per_second(app)
    return x + round(fade) + 12 + 9, y + 1 + 8


def takes_drawn(app, names=("Take A", "Take B")):
    shown = {c["name"]: c for c in app.clips() if c["name"] in names}
    return shown if len(shown) == len(names) else None


def open_folder(app):
    """A click on the comp's triangle: its take folder open; the comp result and the take blocks."""
    comp = comp_result(app)
    app.click(*triangle(app, comp))
    takes = app.wait(lambda: takes_drawn(app), "Take A and Take B drawn in the folder")
    return comp_result(app), takes


@test(project=COMPS, covers=["Take folder", "Loop-record takes → **take lanes** stacked under a track"])
def the_triangle_opens_the_take_folder_under_the_comp_and_shuts_it(app):
    """A click on the comp's triangle shows its takes, each on a row of its own under the comp's
    lane; a second click shuts the folder."""
    assert not takes_drawn(app, ("Take A",)), "shut as saved"
    comp, takes = open_folder(app)
    a, b = takes["Take A"]["rect"], takes["Take B"]["rect"]
    assert a[1] >= comp["rect"][1] + comp["rect"][3], f"Take A under the comp: {a} vs {comp['rect']}"
    assert b[1] >= a[1] + a[3] - 1, f"Take B on the row under Take A: {b} vs {a}"
    time.sleep(0.7)  # two clicks this close would be a double click
    app.click(*triangle(app, comp))
    app.wait(lambda: not takes_drawn(app, ("Take A",)), "the folder shut")


@test(project=COMPS, covers=["Comp tool"])
def a_swipe_on_a_take_row_comps_that_take_in(app):
    """A drag across Take A's row from 60 % of the region on: that stretch of the comp plays Take A
    now."""
    app.snap_off()
    comp, takes = open_folder(app)
    cg = comp["id"]
    before = segments(app, cg)
    ta = takes["Take A"]["rect"]
    pps = px_per_second(app)
    x0 = comp["rect"][0] + comp["rect"][2] * 0.6
    y = ta[1] + ta[3] * 0.7
    app.drag((x0, y), (x0 + 0.25 * pps, y))
    after = app.wait(lambda: (lambda s: s if s != before else None)(segments(app, cg)), "the comp changed")
    start = (x0 - comp["rect"][0]) / pps + app.props(cg)["startSec"]
    hit = [s for s in after if s[0] == 0 and near(s[1], start, 3 / pps)]
    assert hit, f"a Take A segment from {start:.3f} s: {before} -> {after}"
    assert near(hit[0][2], start + 0.25, 3 / pps), f"to {start + 0.25:.3f} s: {hit[0]}"


@test(project=COMPS, covers=["Take folder", "In-lane editing + move clips / takes between **lanes, comps and tracks**"])
def a_takes_menu_reverses_it_and_deletes_it(app):
    """Take B's menu in its row: Reverse reverses that take (one undo takes it back); Delete take
    takes it out of the comp."""
    comp, takes = open_folder(app)
    tb = takes["Take B"]
    at = inside(tb["rect"], 0.5, 0.7)
    app.context_menu(*at, "Reverse")
    app.wait(lambda: app.props(tb["id"])["reversed"], "Take B reversed")
    app.key("cmd+z")
    app.wait(lambda: not app.props(tb["id"])["reversed"], "one undo")
    app.context_menu(*at, "Delete take")
    app.wait(lambda: tb["id"] not in app.props(comp["id"])["takes"], f"Take B out of {app.props(comp['id'])['takes']}")
    assert len(app.props(comp["id"])["takes"]) == 1, app.props(comp["id"])["takes"]


@test(project=COMPS, covers=["In-lane editing + move clips / takes between **lanes, comps and tracks**"])
def an_alt_slid_take_lands_as_a_clip_on_another_tracks_base_lane(app):
    """⌥-dragging Take B onto a new track previews there, then releases it as that track's clip."""
    app.snap_off()
    comp, takes = open_folder(app)
    take = takes["Take B"]
    before_tracks = set(app.state()["tracks"])
    app.menu("Track", "Add Track")
    target_id = app.wait(
        lambda: next((i for i in app.state()["tracks"] if i not in before_tracks), None),
        "a target track",
    )
    target = app.wait(
        lambda: next((row for row in app.tracks() if row["id"] == target_id), None),
        "the target lane on screen",
    )
    before_clips = set(app.props(target_id).get("clips", []))
    source = inside(app.clip("Take B")["rect"], 0.5, 0.85)
    app.drag(source, inside(target["lane"], 0.5, 0.5), mods="alt")
    app.wait(
        lambda: take["id"] not in app.props(comp["id"]).get("takes", []),
        "Take B moved out of the comp",
    )
    added = set(app.props(target_id).get("clips", [])) - before_clips
    assert len(added) == 1, f"one clip on target {target_id}: {added}"
    clip = added.pop()
    assert app.box(clip)["type"] == "AudioClip", f"the moved take is an audio clip: {app.box(clip)}"


@test(project=COMPS, covers=["In-lane editing + move clips / takes between **lanes, comps and tracks**"])
def an_alt_slid_take_lands_as_a_clip_on_a_frozen_tracks_base_lane(app):
    """A frozen track draws its render, and a take ⌥-slid onto it still lands there as a clip (C++
    shows the drop ghost over the render too). Take B goes to a new track, which is frozen; then
    Take A is slid onto the frozen lane. The probe's scene has no ghost to read, and a drag is
    delivered whole, so the held ghost is proved in-process (tests/arrangement_folds.rs)."""
    from suites.tracks import select

    app.snap_off()
    comp, takes = open_folder(app)
    before_tracks = set(app.state()["tracks"])
    app.menu("Track", "Add Track")
    target_id = app.wait(
        lambda: next((i for i in app.state()["tracks"] if i not in before_tracks), None),
        "a target track",
    )
    target = app.wait(
        lambda: next((row for row in app.tracks() if row["id"] == target_id), None),
        "the target lane on screen",
    )
    app.drag(inside(takes["Take B"]["rect"], 0.5, 0.85), inside(target["lane"], 0.5, 0.5), mods="alt")
    app.wait(lambda: len(app.props(target_id).get("clips", [])) == 1, "Take B on the target")
    select(app, target["name"])
    app.menu("Track", "Freeze Track")
    app.wait(lambda: app.props(target_id).get("frozen"), "the target frozen", 30)
    app.wait(
        lambda: [f for f in app.scene()["arrangement"].get("frozen", []) if f["name"] == target["name"]],
        "the target's frozen block drawn",
    )
    frozen = next(row for row in app.tracks() if row["id"] == target_id)
    take_a = app.wait(lambda: next((c for c in app.clips() if c["name"] == "Take A"), None), "Take A drawn")
    before = set(app.props(target_id).get("clips", []))
    app.drag(inside(take_a["rect"], 0.5, 0.85), inside(frozen["lane"], 0.5, 0.5), mods="alt")
    app.wait(
        lambda: take_a["id"] not in app.props(comp["id"]).get("takes", []),
        "Take A moved out of the comp",
    )
    added = set(app.props(target_id).get("clips", [])) - before
    assert len(added) == 1, f"one clip landed on the frozen track {target_id}: {added}"
    assert app.box(added.pop())["type"] == "AudioClip", "the moved take is an audio clip"
    assert app.props(target_id).get("frozen"), "the track is still frozen"


@test(project=COMPS, covers=["Take folder"])
def a_take_rows_mute_switch_mutes_its_take(app):
    """The mute switch at the start of Take A's row mutes Take A, and again unmutes it."""
    comp, takes = open_folder(app)
    ta = takes["Take A"]
    x, y, w, h = ta["rect"]
    # arrangement_folds::control_rects: 13 px squares 18 px into the row, from the folder's left.
    row_y, row_h = y - 1, h + 2
    by = min(row_y + 18, row_y + row_h - 16)
    mute = (comp["rect"][0] + 2 + 6.5, by + 1 + 6.5)
    app.click(*mute)
    app.wait(lambda: app.props(ta["id"]).get("muted"), "Take A muted")
    time.sleep(0.7)  # not a double click
    app.click(*mute)
    app.wait(lambda: not app.props(ta["id"]).get("muted"), "Take A unmuted")


@test(project=COMPS, covers=["In-lane editing + move clips / takes between **lanes, comps and tracks**"])
def a_takes_left_edge_is_trimmed_in_its_row(app):
    """Take B's left edge dragged 20 px right in its row trims the take; one undo restores it."""
    app.snap_off()
    comp, takes = open_folder(app)
    tb = takes["Take B"]
    keys = ("startSec", "offsetSec", "lengthSec", "takeSlideSec", "takeTrimLSec", "takeTrimRSec")
    before = {k: app.props(tb["id"]).get(k) for k in keys}
    x, y, w, h = tb["rect"]
    app.drag((x + 1, y + h - 6), (x + 21, y + h - 6))
    after = app.wait(lambda: (lambda a: a if a != before else None)({k: app.props(tb["id"]).get(k) for k in keys}),
                     "Take B trimmed")
    now = clip_rect(app, tb["id"])
    assert now and now[0] > x + 10, f"its block starts later: {x} -> {now}"
    app.key("cmd+z")
    app.wait(lambda: {k: app.props(tb["id"]).get(k) for k in keys} == before, f"one undo: {after} -> {before}")


def clip_rect(app, clip_id):
    found = [c["rect"] for c in app.clips() if c["id"] == clip_id]
    return found[0] if found else None


@test(project=COMPS, covers=["Comp result is a **first-class clip**"])
def the_comp_result_moves_like_a_clip_and_one_undo_takes_it_back(app):
    """The comp result dragged 60 px later starts later, its takes with it; ⌘Z puts it back."""
    app.snap_off()
    comp = comp_result(app)
    cg = comp["id"]
    s0 = app.props(cg)["startSec"]
    a = grip(comp)
    app.drag(a, (a[0] + 60, a[1]))
    s1 = app.wait(lambda: (lambda s: s if s > s0 + 0.01 else None)(app.props(cg)["startSec"]),
                  f"the comp moved (segments {segments(app, cg)})")
    assert near(s1 - s0, 60 / px_per_second(app), 3 / px_per_second(app)), f"moved {s1 - s0:.3f} s for 60 px"
    app.key("cmd+z")
    app.wait(lambda: near(app.props(cg)["startSec"], s0, 1e-6), "undo put it back")


@test(project=COMPS, covers=["Comp result is a **first-class clip**"])
def the_comp_results_right_edge_trims_its_region(app):
    """The comp result's right edge dragged 40 px left shortens its region."""
    app.snap_off()
    comp = comp_result(app)
    cg = comp["id"]
    l0 = app.props(cg)["loopLengthSec"]
    x, y, w, h = comp["rect"]
    app.drag((x + w - 2, y + h * 0.85), (x + w - 42, y + h * 0.85))
    l1 = app.wait(lambda: (lambda l: l if l < l0 - 0.01 else None)(app.props(cg)["loopLengthSec"]), "the region shorter")
    pps = px_per_second(app)
    assert near(l1, l0 - 40 / pps, 3 / pps), f"region {l0} -> {l1}, expected {l0 - 40 / pps:.3f}"


@test(project=COMPS, covers=["Comp result is a **first-class clip**", "Structural"])
def split_at_playhead_cuts_the_comp_result_in_two(app):
    """The toolbar's Split at Playhead with the comp result selected and the playhead at 1 s: two
    comps, meeting there."""
    app.snap_off()
    comp = comp_result(app)
    # A click on it also locates the playhead: select first, then locate.
    app.click(*grip(comp))
    # The state's selected_clips lists audio clips only; the scene says a comp is selected.
    app.wait(lambda: comp_result(app)["selected"], "the comp selected")
    pos = locate(app, 1.0)
    app.button("Split at Playhead")
    groups = app.wait(lambda: (lambda g: g if len(g) == 2 else None)(comp_groups(app)), "two comps")
    spans = sorted((g["props"]["startSec"], g["props"]["loopLengthSec"]) for g in groups)
    assert near(spans[1][0], pos, 1e-3), f"the second starts at the playhead {pos:.4f}: {spans}"
    assert near(spans[0][0] + spans[0][1], pos, 1e-3), f"the first ends there: {spans}"


@test(project=COMPS, covers=["Comp result is a **first-class clip**"])
def the_comp_results_menu_mutes_it_and_sets_its_crossfade(app):
    """The comp result's menu: Mute mutes it (drawn muted); Crossfade 20 ms sets its comp's
    crossfade."""
    comp = comp_result(app)
    cg = comp["id"]
    app.context_menu(*body(comp), "Mute")
    app.wait(lambda: app.props(cg).get("muted"), "the comp muted")
    app.wait(lambda: comp_result(app)["muted"], "drawn muted")
    app.context_menu(*body(comp), "20 ms")

    def active_xfade():
        p = app.props(cg)
        return p["comps"][p.get("activeComp", 0)].get("xfadeSec")
    app.wait(lambda: near(active_xfade(), 0.02, 1e-4), "the active comp's crossfade 20 ms (was 10)")


@test(project=COMPS, covers=["Comp result is a **first-class clip**", "In-place editing"])
def the_comp_results_menu_renames_it(app):
    """The comp result's menu: Rename opens a field over it; typed and Return, it is named so."""
    comp = comp_result(app)
    app.context_menu(*body(comp), "Rename")
    app.type("Chorus")
    app.key("return")
    app.wait(lambda: app.props(comp["id"]).get("name") == "Chorus", "the comp named Chorus")
    app.wait(lambda: comp_result(app)["name"] == "Chorus", "and drawn so")


@test(project=COMPS, covers=["Comp tool"])
def edit_comp_duplicates_and_deletes_the_active_comp(app):
    """With the comp result selected, Edit > Comp > Duplicate Comp adds a comp that plays; Delete
    Comp takes it away again."""
    comp = comp_result(app)
    cg = comp["id"]
    n = len(app.props(cg)["comps"])
    app.click(*grip(comp))
    app.wait(lambda: comp_result(app)["selected"], "the comp selected")
    app.menu("Edit", "Comp", "Duplicate Comp")
    app.wait(lambda: len(app.props(cg)["comps"]) == n + 1, f"{n + 1} comps")
    assert app.props(cg).get("activeComp") == n, f"the copy plays: activeComp {app.props(cg).get('activeComp')}"
    app.menu("Edit", "Comp", "Delete Comp")
    app.wait(lambda: len(app.props(cg)["comps"]) == n, f"{n} comps again")


@test(project=PLAIN, covers=["In-lane editing + move clips / takes between **lanes, comps and tracks**",
                             "Comp result is a **first-class clip**"])
def clips_made_into_a_comp_and_its_takes_unpacked_onto_tracks(app):
    """A1 and A2 selected, the menu's Make Comp from Clips: one comp on Tone A whose takes they
    are. Its menu's Unpack Takes to Tracks then puts the takes on new tracks, the comp kept."""
    a1, a2 = app.clip("A1"), app.clip("A2")
    app.click(*body(a1))
    app.modclick(*body(a2), "cmd")
    app.wait(lambda: len(app.state()["view"]["selected_clips"]) == 2, "both selected")
    app.context_menu(*body(a2), "Make Comp from Clips")
    groups = app.wait(lambda: comp_groups(app), "a comp")
    cg = groups[0]["id"]
    # Each clip becomes a new raw take box named after it (C++ `Project::clipsToComp`); the clips
    # themselves are gone.
    takes = app.props(cg)["takes"]
    names = sorted(app.props(t).get("name") for t in takes)
    assert names == ["A1", "A2"], f"A1 and A2 are its takes: {takes} named {names}"
    assert app.box(a1["id"]) is None and app.box(a2["id"]) is None, "the clips became the takes"
    tone_a = app.track_box("Tone A")["props"]
    assert not tone_a.get("clips"), f"Tone A holds no loose clips now: {tone_a.get('clips')}"
    had = set(app.state()["tracks"])
    app.context_menu(*body(comp_result(app)), "Unpack Takes to Tracks")
    app.wait(lambda: len(app.state()["tracks"]) > len(had), "tracks added")
    added = [b for b in app.track_boxes() if b["id"] not in had]
    carried = sum(len(b["props"].get("clips", [])) for b in added)
    assert carried == 2, f"the new tracks carry the two takes' audio: {[(b['props'].get('name'), b['props'].get('clips')) for b in added]}"
    assert app.box(cg), "the comp kept"
