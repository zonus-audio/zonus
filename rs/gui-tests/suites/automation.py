"""Automation: envelope bands under their tracks -- made and put away from a track's menu, points
added, removed, dragged and typed in the band, the band's and its header block's menus, the View
commands over every band, and a control an envelope reads that a hand cannot keep.

The probe's scene has no envelope bands: they are found from the track's block (its lane rect holds
the track's own lane and then its bands, in the order the model lists them), its box's stored
heights, and a clip whose time span is known for the time axis. `bands()` fails with the numbers it
saw when that arithmetic does not add up, rather than clicking somewhere else.
"""

from harness import Failure, test

AUTO = "automation.zproj"
PLAIN = "audio-plain.zproj"
TRACK = "Automated"
# track_layout.rs: a track's default height, and a band's default, smallest and largest height.
TRACK_H, BAND_H, BAND_MIN, BAND_MAX = 84, 58, 28, 300


# --- helpers ---------------------------------------------------------------------------------



def roomy(app):
    """The mixer put away, so the arrangement has the height for a track and three bands."""
    if "mixer" in app.state()["shown"]:
        app.menu("View", "Show Mixer")
        app.wait(lambda: "mixer" not in app.state()["shown"], "the mixer hidden")






def lanes_of(app, track_box):
    """The Automation boxes a track shows, in the model's order: the track's own, then each FX
    tree's and its devices' (`Project::track_automation_lanes`)."""
    by_id = {b["id"]: b for b in app.graph()["boxes"]}
    # An undone envelope leaves the key null, not absent: `or []` throughout.
    out = list(track_box["props"].get("automation") or [])
    for tree in track_box["props"].get("fxTrees") or []:
        t = by_id.get(tree, {}).get("props", {})
        out += t.get("automation") or []
        for d in t.get("fx") or []:
            out += by_id.get(d, {}).get("props", {}).get("automation") or []
    return [by_id[i] for i in out if i in by_id]


def shown(lane):
    p = lane.get("props", {})
    return p.get("viewLaneVisible", True) is not False


def bands(app, name):
    """[(lane box, [x, y, w, h])] for the bands under track name, top to bottom, on screen."""
    row = app.track(name)
    tb = app.track_box(name)
    x, y, w, h = row["lane"]
    lanes = [l for l in lanes_of(app, tb) if shown(l) and not l["props"].get("viewLaneInTrack")]
    stored = [min(max(l["props"].get("viewLaneH") or BAND_H, BAND_MIN), BAND_MAX) for l in lanes]
    base = min(max(tb["props"].get("heightPx") or TRACK_H, 40), 600)
    zoom = h / (base + sum(stored))
    top = y + round(base * zoom)
    out = []
    for lane, s in zip(lanes, stored):
        bh = max(round(s * zoom), BAND_MIN)
        out.append((lane, [x, top, w, bh]))
        top += bh
    if lanes and abs(top - (y + h)) > 2:
        raise Failure(f"{name}'s bands do not fill its block: lane {row['lane']}, base {base}, "
                      f"stored {stored}, zoom {zoom:.3f}, ended at {top}")
    lanes_rect = app.scene()["arrangement"]["lanes"]
    for lane, r in out:
        if r[1] + r[3] > lanes_rect[1] + lanes_rect[3]:
            raise Failure(f"band {lane['props']['autoKey']} at {r} is below the lanes {lanes_rect}")
    return out


def band(app, key, name=TRACK):
    found = [(l, r) for l, r in bands(app, name) if l["props"].get("autoKey") == key]
    if not found:
        raise Failure(f"no {key} band under {name}: {[l['props'].get('autoKey') for l, _ in bands(app, name)]}")
    return found[0]


def x_at(app, sec):
    """The screen x of a time, from the Tone clip (0 s to 4 s in automation.zproj)."""
    x, _, w, _ = app.clip("Tone")["rect"]
    return x + w * sec / 4.0


def pan_y(rect, value):
    """Where a pan value sits in its band (linear, -1 at the bottom, +1 at the top)."""
    u = (value + 1) / 2
    return rect[1] + (1 - u) * (rect[3] - 1)


def points(app, lane_id):
    return app.props(lane_id).get("points", [])


def lane_box(app, track, key):
    return next((l for l in lanes_of(app, app.track_box(track)) if l["props"].get("autoKey") == key), None)


# --- envelopes from a track's menu -------------------------------------------------------------

@test(project=PLAIN, covers=["Parameter automation lanes"])
def volume_from_a_tracks_menu_adds_its_envelope_band(app):
    """Tone A's header menu, Envelopes > Volume: a volume envelope seeded at the fader's value, a
    band under the track; ⌘Z takes it away."""
    h0 = app.track("Tone A")["lane"][3]
    app.context_menu(*app.header_point("Tone A", TRACK_H * 0.9), "Envelopes", "Volume")
    lane = app.wait(lambda: lane_box(app, "Tone A", "gain"), "a gain Automation box on Tone A")
    pts = lane["props"].get("points", [])
    assert len(pts) == 1 and abs(pts[0]["value"] - 1.0) < 1e-6, f"one point at the fader's unity: {pts}"
    h1 = app.wait(lambda: (lambda h: h if h > h0 else None)(app.track("Tone A")["lane"][3]), "the block grew")
    assert BAND_MIN <= h1 - h0 <= BAND_MAX, f"a band of {h1 - h0} px under the track ({h0} -> {h1})"
    app.key("cmd+z")
    app.wait(lambda: lane_box(app, "Tone A", "gain") is None, "undo removed the envelope")
    app.wait(lambda: app.track("Tone A")["lane"][3] == h0, f"the block back to {h0} px")


@test(project=AUTO, covers=["Parameter automation lanes"])
def a_shown_envelope_is_put_away_and_back_from_the_tracks_menu(app):
    """Automated's Envelopes > Volume (ticked) hides its band, keeping the points; again shows it."""
    roomy(app)
    gain = lane_box(app, TRACK, "gain")
    pts = gain["props"]["points"]
    h0 = app.track(TRACK)["lane"][3]
    app.context_menu(*app.header_point(TRACK, TRACK_H * 0.9), "Envelopes", "Volume")
    app.wait(lambda: app.props(gain["id"]).get("viewLaneVisible") is False, "the volume band hidden")
    h1 = app.track(TRACK)["lane"][3]
    assert h1 < h0, f"the block shorter: {h0} -> {h1}"
    assert app.props(gain["id"])["points"] == pts, "the envelope kept"
    app.context_menu(*app.header_point(TRACK, TRACK_H * 0.9), "Envelopes", "Volume")
    app.wait(lambda: app.props(gain["id"]).get("viewLaneVisible") is not False, "shown again")
    app.wait(lambda: app.track(TRACK)["lane"][3] == h0, f"the block back to {h0} px")


# --- points in the band ------------------------------------------------------------------------

@test(project=AUTO, covers=["Parameter automation lanes"])
def shift_click_in_a_band_adds_a_point_on_the_curve_and_removes_it(app):
    """⇧-click in the pan band at 3 s adds a point where the curve is (0.5 between -1 and +1);
    ⇧-click on that point removes it."""
    roomy(app)
    app.snap_off()
    lane, r = band(app, "pan")
    before = points(app, lane["id"])
    x = x_at(app, 3.0)
    app.modclick(x, r[1] + r[3] * 0.5, "shift")
    pts = app.wait(lambda: (lambda p: p if len(p) == len(before) + 1 else None)(points(app, lane["id"])),
                   f"a point added to {len(before)}")
    new = [p for p in pts if p not in before][0]
    assert abs(new["posSec"] - 3.0) < 0.1, f"at {new['posSec']} s, clicked at 3 s"
    assert abs(new["value"] - 0.5) < 0.05, f"on the curve: {new['value']}, expected 0.5"
    app.modclick(x, pan_y(r, new["value"]), "shift")
    app.wait(lambda: points(app, lane["id"]) == before, f"removed again: {points(app, lane['id'])}")


@test(project=AUTO, covers=["Parameter automation lanes"])
def a_point_dragged_down_lowers_its_value_and_one_undo_takes_it_back(app):
    """The pan point at 4 s (+1, the band's top) dragged 20 px down holds a lower value; ⌘Z undoes."""
    roomy(app)
    lane, r = band(app, "pan")
    before = points(app, lane["id"])
    i = next(k for k, p in enumerate(before) if abs(p["posSec"] - 4.0) < 1e-6)
    assert abs(before[i]["value"] - 1.0) < 1e-6, before
    a = (x_at(app, 4.0), pan_y(r, 1.0) + 1)
    app.drag(a, (a[0], a[1] + 20))
    after = app.wait(lambda: (lambda p: p if p[i]["value"] < 0.9 else None)(points(app, lane["id"])),
                     "the point went down")
    assert len(after) == len(before), f"moved, not added: {after}"
    app.key("cmd+z")
    app.wait(lambda: points(app, lane["id"]) == before, "one undo")


@test(project=AUTO, covers=["Parameter automation lanes", "In-place editing"])
def set_value_on_a_points_menu_types_its_value(app):
    """The pan point at 4 s, its menu's Set Value, 0.25 typed: the point holds 0.25; ⌘Z undoes."""
    roomy(app)
    lane, r = band(app, "pan")
    before = points(app, lane["id"])
    i = next(k for k, p in enumerate(before) if abs(p["posSec"] - 4.0) < 1e-6)
    app.context_menu(x_at(app, 4.0), pan_y(r, 1.0) + 1, "Set Value")
    app.wait_for("AXTextField")
    app.key("cmd+a")
    app.type("0.25")
    app.key("return")
    app.wait(lambda: abs(points(app, lane["id"])[i]["value"] - 0.25) < 1e-3,
             f"point {i} holds 0.25")
    assert abs(points(app, lane["id"])[i]["posSec"] - 4.0) < 1e-6, "it stayed at 4 s"
    app.key("cmd+z")
    app.wait(lambda: points(app, lane["id"]) == before, "one undo")


# --- the band's menu and its header block's -------------------------------------------------------

def past_the_points(app, r):
    """A point in the band right of its last point: the lane's own menu, not a point's or segment's."""
    lanes = app.scene()["arrangement"]["lanes"]
    return lanes[0] + lanes[2] - 6, r[1] + r[3] * 0.5


@test(project=AUTO, covers=["Parameter automation lanes"])
def a_bands_menu_bypasses_the_envelope_as_an_undo_step(app):
    """The pan band's menu past its points, Bypass Envelope: autoEnabled off; ⌘Z turns it on."""
    roomy(app)
    lane, r = band(app, "pan")
    app.context_menu(*past_the_points(app, r), "Bypass Envelope")
    app.wait(lambda: app.props(lane["id"]).get("autoEnabled") is False, "the envelope bypassed")
    app.key("cmd+z")
    app.wait(lambda: app.props(lane["id"]).get("autoEnabled") is not False, "undo enabled it")


@test(project=AUTO, covers=["Parameter automation lanes"])
def a_bands_menu_sets_its_height(app):
    """The pan band's menu, Lane Height > Large: the band 110 px tall, the track's block taller."""
    roomy(app)
    lane, r = band(app, "pan")
    h0 = app.track(TRACK)["lane"][3]
    app.context_menu(*past_the_points(app, r), "Lane Height", "Large")
    app.wait(lambda: app.props(lane["id"]).get("viewLaneH") == 110, "viewLaneH 110")
    app.wait(lambda: app.track(TRACK)["lane"][3] > h0, f"the block taller than {h0} px")
    _, r2 = band(app, "pan")
    assert r2[3] > r[3], f"the band taller: {r[3]} -> {r2[3]}"


@test(project=AUTO, covers=["Parameter automation lanes"])
def a_bands_menu_custom_colour_opens_the_chooser_as_the_header_blocks_does(app):
    """The pan band's menu, Colour > Custom...: the colour chooser opens (the window gains
    elements the menu alone did not show), and Escape puts it away leaving the lane's colour as it
    was; then the same item from the header block's menu opens it too. Written to compare the two
    menus' paths: both must open the same chooser."""
    roomy(app)
    lane, r = band(app, "pan")
    before = app.props(lane["id"]).get("colour", 0)

    def chooser_opens(open_menu):
        quiet = len(app.ax())
        open_menu()
        app.wait(lambda: len(app.ax()) != quiet,
                 f"the chooser open: {quiet} elements before, {len(app.ax())} now")
        app.key("escape")
        app.wait(lambda: len(app.ax()) == quiet, f"the chooser put away: {quiet} elements")
        assert app.props(lane["id"]).get("colour", 0) == before, \
            f"Escape left the colour {before}, is {app.props(lane['id']).get('colour')}"

    chooser_opens(lambda: app.context_menu(*past_the_points(app, r), "Colour", "Custom..."))
    chooser_opens(lambda: app.context_menu(*header_block(app, r), "Colour", "Custom..."))


def header_block(app, r):
    """The band's header block, in the header column beside it."""
    hx, _, hw, _ = app.track(TRACK)["header"]
    return hx + hw * 0.4, r[1] + r[3] * 0.5


@test(project=AUTO, covers=["Parameter automation lanes"])
def a_bands_header_block_arms_its_mode(app):
    """The volume band's header block, Mode (Read) > Latch: the lane stored as Latch (2)."""
    roomy(app)
    lane, r = band(app, "gain")
    app.context_menu(*header_block(app, r), "Mode (Read)", "Latch")
    app.wait(lambda: app.props(lane["id"]).get("autoMode") == 2, "autoMode Latch")


@test(project=AUTO, covers=["Parameter automation lanes"])
def a_bands_header_block_removes_the_envelope_as_one_undo_step(app):
    """The pan band's header block, Remove Envelope: the box and its band gone; ⌘Z brings both."""
    roomy(app)
    lane, r = band(app, "pan")
    pts = points(app, lane["id"])
    h0 = app.track(TRACK)["lane"][3]
    app.context_menu(*header_block(app, r), "Remove Envelope")
    app.wait(lambda: app.box(lane["id"]) is None, "the pan Automation box deleted")
    assert lane["id"] not in app.track_box(TRACK)["props"].get("automation", []), "unlinked from the track"
    app.wait(lambda: app.track(TRACK)["lane"][3] < h0, "its band gone")
    app.key("cmd+z")
    app.wait(lambda: app.box(lane["id"]) is not None, "undo brought it back")
    assert points(app, lane["id"]) == pts, "with its points"


# --- the View commands -------------------------------------------------------------------------

@test(project=AUTO, covers=["Parameter automation lanes", "Commands, shortcuts & menus"])
def view_automation_puts_every_band_away_and_back(app):
    """View > Automation: the Automated block down to its own lane; again, its bands back."""
    roomy(app)
    h0 = app.track(TRACK)["lane"][3]
    assert bands(app, TRACK), "bands shown at the start"
    app.menu("View", "Automation")
    h1 = app.wait(lambda: (lambda h: h if h < h0 else None)(app.track(TRACK)["lane"][3]), "the bands put away")
    assert abs(h1 - TRACK_H) <= TRACK_H * 0.5, f"about the track's own height: {h1}"
    lanes = lanes_of(app, app.track_box(TRACK))
    assert all(shown(l) for l in lanes), "each lane's own switch kept"
    app.menu("View", "Automation")
    app.wait(lambda: app.track(TRACK)["lane"][3] == h0, f"back to {h0} px")


@test(project=AUTO, covers=["Parameter automation lanes"])
def taller_envelope_lanes_grows_the_selected_tracks_bands(app):
    """Automated selected, View > Taller Envelope Lanes: each of its bands a step (12 px) taller."""
    roomy(app)
    app.click(*app.header_point(TRACK, TRACK_H * 0.9))
    tid = app.track_box(TRACK)["id"]
    app.wait(lambda: app.state()["view"]["selected_tracks"] == [tid], "Automated selected")
    app.menu("View", "Taller Envelope Lanes")
    want = BAND_H + 12
    app.wait(lambda: all(l["props"].get("viewLaneH") == want for l in lanes_of(app, app.track_box(TRACK))),
             f"every lane of Automated stored {want} px: "
             f"{[l['props'].get('viewLaneH') for l in lanes_of(app, app.track_box(TRACK))]}")


# --- a control an envelope reads -------------------------------------------------------------------

def drag_fader(app, name):
    f = app.track(name)["slots"].get("fader")
    if not f:
        raise Failure(f"no fader on {name}'s header: {list(app.track(name)['slots'])}")
    a = (f[0] + f[2] * 0.5, f[1] + f[3] * 0.5)
    app.drag(a, (f[0] + f[2] * 0.15, a[1]))


@test(project=AUTO, covers=["Parameter automation lanes"])
def a_fader_an_envelope_reads_is_not_kept(app):
    """A drag on Automated's header fader (its volume follows an envelope) leaves the stored gain;
    the same drag on a new track's fader is kept."""
    roomy(app)
    gain = app.track_box(TRACK)["props"]["gain"]
    drag_fader(app, TRACK)
    had = set(app.state()["tracks"])
    app.key("cmd+t")
    fresh = app.wait(lambda: [i for i in app.state()["tracks"] if i not in had], "a new track")
    new = app.props(fresh[0])["name"]
    drag_fader(app, new)
    app.wait(lambda: abs(app.track_box(new)["props"].get("gain", 1.0) - 1.0) > 1e-3,
             f"the drag kept on {new}, which has no envelope")
    now = app.track_box(TRACK)["props"]["gain"]
    assert now == gain, f"the envelope's track kept {gain}, holds {now}"


@test(project=AUTO, covers=["Parameter automation lanes", "Transport"])
def while_the_envelope_plays_a_fader_drag_is_not_kept(app):
    """Rolling from the start, a drag on Automated's fader is heard and not written: the stored
    gain and the envelope's points are what they were after Stop."""
    roomy(app)
    gain = app.track_box(TRACK)["props"]["gain"]
    lane = lane_box(app, TRACK, "gain")
    app.button("Return to Start")
    app.button("Play / Pause")
    app.wait(lambda: app.transport()["playing"] and app.transport()["position"] > 0.5, "rolling past 0.5 s")
    drag_fader(app, TRACK)
    app.button("Stop")
    app.wait(lambda: not app.transport()["playing"], "stopped")
    assert app.track_box(TRACK)["props"]["gain"] == gain, app.track_box(TRACK)["props"]["gain"]
    assert points(app, lane["id"]) == lane["props"]["points"], "the envelope untouched in Read"
