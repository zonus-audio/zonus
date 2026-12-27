"""Tracks in the arrangement: the header's switches and menus, folders, selection, names, heights
and freezing -- each reached the way a person reaches it, each checked in the box graph."""

import time

from harness import Failure, centre, test, until

PLAIN = "audio-plain.zproj"
ROUTING = "routing.zproj"

# header_menu::PALETTE, packed ARGB.
RED = 0xFFE06C4F
GREEN = 0xFF43C59E
# A pause longer than a double click, so two clicks stay two single clicks (an input timing, not
# a wait for an outcome).
CLICK_APART = 0.7


def body(row):
    """A point on a header's body, left of its controls: a press there selects, a drag moves."""
    x, y, w, h = row["header"]
    return x + 6, y + min(h / 2, 40)


def ids_of(app, *names):
    return [app.track(n)["id"] for n in names]


def selected(app):
    return set(app.state()["view"]["selected_tracks"])


def select(app, name):
    """A plain click on the track's header body; waits until it alone is selected."""
    row = app.track(name)
    app.click(*body(row))
    app.wait(lambda: selected(app) == {row["id"]}, f"{name} alone selected")
    return row["id"]


def order(app, *ids):
    """The positions of ids in the project's track order."""
    tracks = app.state()["tracks"]
    return [tracks.index(i) for i in ids]




def colour_of(app, track_id):
    return (app.props(track_id).get("colour") or 0) & 0xFFFFFFFF


# --- Unified tracks ----------------------------------------------------------------------------


@test(project=PLAIN, covers=["Unified tracks", "Track ops"])
def the_plus_and_the_track_menu_add_the_same_kind_of_track(app):
    """The + under the tracks and Track > Add Track each add a track with the header of any other."""
    before = list(app.state()["tracks"])
    add = app.scene()["arrangement"]["add_button"]
    assert add, "the + button is on screen"
    app.click(*centre(add))
    app.wait(lambda: len(app.state()["tracks"]) == len(before) + 1, "the + added a track")
    app.menu("Track", "Add Track")
    app.wait(lambda: len(app.state()["tracks"]) == len(before) + 2, "Track > Add Track added another")
    new = [i for i in app.state()["tracks"] if i not in before]
    assert all(app.box(i)["type"] == "Track" for i in new), [app.box(i)["type"] for i in new]
    reference = set(app.track("Tone A")["slots"])
    rows = {r["id"]: r for r in app.tracks()}
    for i in new:
        assert i in rows, f"the new track {i} has a row on screen: {list(rows)}"
        slots = set(rows[i]["slots"])
        assert slots == reference, f"{rows[i]['name']} has {sorted(slots)}, Tone A {sorted(reference)}"
    assert selected(app) == {new[-1]}, f"the track added last is selected: {selected(app)}"


@test(project=PLAIN, covers=["Unified tracks"])
def the_headers_switches_write_the_track(app):
    """M, R (arm) and the monitor on a header flip the track's box, and a second click flips back."""
    row = app.track("Tone A")
    tid = row["id"]
    for slot, key in (("mute", "muted"), ("arm", "armed"), ("monitor", "monitoring")):
        assert slot in row["slots"], f"{slot} on Tone A's header: {sorted(row['slots'])}"
        before = bool(app.props(tid).get(key))
        app.click_rect(app.track("Tone A")["slots"][slot])
        app.wait(lambda: bool(app.props(tid).get(key)) != before, f"{slot} flipped {key} from {before}")
        app.click_rect(app.track("Tone A")["slots"][slot])
        app.wait(lambda: bool(app.props(tid).get(key)) == before, f"a second {slot} click put {key} back")
    muted = app.track_box("Muted")
    assert muted["props"]["muted"], "Muted opens muted"
    app.click_rect(app.track("Muted")["slots"]["mute"])
    app.wait(lambda: not app.props(muted["id"])["muted"], "Muted unmuted from its header")


@test(project=PLAIN, covers=["Unified tracks"])
def a_track_with_audio_takes_a_midi_clip_too(app):
    """Track > Add MIDI Clip on Tone A, which holds audio, puts a MIDI clip on the same track."""
    tid = select(app, "Tone A")
    audio = list(app.props(tid).get("clips", []))
    assert audio, "Tone A holds audio clips"
    app.key("end")  # Go to End: past the audio, where the new clip lands
    app.wait(lambda: app.transport()["position"] > 0, "the playhead at the end of the clips")
    app.menu("Track", "Add MIDI Clip")
    midi = app.wait(lambda: app.props(tid).get("midiClips"), "a MIDI clip on Tone A")
    assert app.box(midi[0])["type"] == "MidiClip", app.box(midi[0])["type"]
    assert app.props(tid).get("clips") == audio, "its audio clips stay"
    app.wait(lambda: "pianoroll" in app.state()["shown"], "the MIDI editor opened on it")


# --- Solo modes --------------------------------------------------------------------------------


@test(project=PLAIN, covers=["Solo modes (solo-safe · exclusive)"])
def solo_exclusive_and_solo_safe_from_the_header(app):
    """S solos; ⌘-click on another S solos it alone, again clears every solo; right-click is solo-safe."""
    a, b = ids_of(app, "Tone A", "Tone B")
    soloed = lambda: {i for i in (a, b) if app.props(i).get("soloed")}  # noqa: E731
    app.click_rect(app.track("Tone A")["slots"]["solo"])
    app.wait(lambda: soloed() == {a}, "Tone A soloed")
    x, y = centre(app.track("Tone B")["slots"]["solo"])
    app.modclick(x, y, "cmd")
    app.wait(lambda: soloed() == {b}, "⌘-click soloed Tone B alone, Tone A unsoloed")
    app.modclick(x, y, "cmd")
    app.wait(lambda: soloed() == set(), "⌘-click on the only solo cleared every solo")
    muted = app.track_box("Muted")["id"]
    assert not app.props(muted).get("soloSafe")
    app.right_click(*centre(app.track("Muted")["slots"]["solo"]))
    app.wait(lambda: app.props(muted).get("soloSafe"), "right-click on S made Muted solo-safe")
    assert not app.menu_items(), f"and opened no menu: {app.menu_items()}"
    app.right_click(*centre(app.track("Muted")["slots"]["solo"]))
    app.wait(lambda: not app.props(muted).get("soloSafe"), "a second right-click took it off")


# --- Folders -----------------------------------------------------------------------------------


@test(project=PLAIN, covers=["Folders / sub-mixes", "Track ops"])
def a_header_dragged_right_nests_the_track_in_a_folder(app):
    """Muted's header dragged up a little and one step right lands inside Tone B, which becomes a
    folder; ⌘Z takes the nesting back in one step."""
    b, m = ids_of(app, "Tone B", "Muted")
    assert not app.props(m).get("parent"), "Muted starts at the top level"
    row = app.track("Muted")
    x0 = app.track("Tone B")["header"][0]
    start = body(row)
    # Above the lane's middle: the gap above Muted, under Tone B; 22 px in: one level deep.
    app.drag(start, (x0 + 22, row["header"][1] + 8))
    app.wait(lambda: app.props(m).get("parent") == b, "Muted's parent is Tone B")
    app.wait(lambda: app.track("Tone B")["folder"], "Tone B shows as a folder")
    # One level is 7 px (C++ kIndentStep), measured against a top-level plain track's name: the
    # folder's own name sits further right, past its disclosure triangle.
    x_top = app.track("Tone A")["slots"]["name"][0]
    indent = app.track("Muted")["slots"]["name"][0] - x_top
    assert 5 <= indent <= 9, f"Muted's name indented one level (7 px) past a top-level track's: {indent} px"
    app.key("cmd+z")
    app.wait(lambda: not app.props(m).get("parent"), "one undo took Muted out again")
    app.wait(lambda: not app.track("Tone B")["folder"], "and Tone B is a plain track again")


@test(project=ROUTING, covers=["Folder collapse"])
def the_folders_disclosure_cycles_open_small_and_collapsed(app):
    """The folder's disclosure: children small, then hidden with their clips, then open again."""
    folder = app.track("Folder")
    fid = folder["id"]
    kids = ("Kid 1", "Kid 2")
    assert all(not app.track(k)["small"] for k in kids), "the children start open"
    x, y, _, _ = folder["header"]
    disclosure = (x + 19, y + 15)

    def collapse():
        return app.props(fid).get("folderCollapse", 0)

    app.click(*disclosure)
    app.wait(lambda: collapse() == 1, "one click: small children")
    for k in kids:
        r = app.track(k)
        assert r["small"] and r["header"][3] < 40, f"{k} drawn small: {r['header']}"
    app.click(*disclosure)
    app.wait(lambda: collapse() == 2, "two clicks: collapsed")
    names = app.wait(lambda: (lambda n: n if not set(kids) & set(n) else None)(
        [t["name"] for t in app.tracks()]), "the children gone from the rows")
    assert "Folder" in names, names
    clips = [c["name"] for c in app.clips()]
    assert not {"K1", "K2"} & set(clips), f"the children's clips are not drawn: {clips}"
    app.click(*disclosure)
    app.wait(lambda: collapse() == 0, "three clicks: open again")
    app.wait(lambda: all(not app.track(k)["small"] for k in kids), "the children full size again")


# --- Track ops ---------------------------------------------------------------------------------


@test(project=PLAIN, covers=["Track ops"])
def a_header_dragged_below_the_next_reorders_the_tracks(app):
    """Tone A's header dragged onto the lower half of Tone B lands after it; ⌘Z puts it back."""
    a, b = ids_of(app, "Tone A", "Tone B")
    assert order(app, a, b)[0] < order(app, a, b)[1], "Tone A starts above Tone B"
    target = app.track("Tone B")["header"]
    app.drag(body(app.track("Tone A")), (target[0] + 4, target[1] + target[3] * 0.75))
    app.wait(lambda: (lambda o: o[0] > o[1])(order(app, a, b)), "Tone A now below Tone B")
    assert not app.props(a).get("parent"), "a drop at the left edge does not nest"
    app.key("cmd+z")
    app.wait(lambda: (lambda o: o[0] < o[1])(order(app, a, b)), "undo put Tone A back above")


@test(project=PLAIN, covers=["Track ops"])
def move_track_up_and_down_from_the_track_menu(app):
    """Track > Move Track Up swaps the selected track with the one above; Move Track Down back."""
    b, m = ids_of(app, "Tone B", "Muted")
    select(app, "Muted")
    app.menu("Track", "Move Track Up")
    app.wait(lambda: (lambda o: o[1] < o[0])(order(app, b, m)), f"Muted above Tone B: {order(app, b, m)}")
    app.menu("Track", "Move Track Down")
    app.wait(lambda: (lambda o: o[1] > o[0])(order(app, b, m)), f"Muted below Tone B again: {order(app, b, m)}")


@test(project=PLAIN, covers=["Track ops"])
def the_header_menu_duplicates_and_deletes_a_track(app):
    """Right-click > Duplicate Track copies Tone A with its clips; Delete Track on the copy removes it."""
    a = app.track("Tone A")["id"]
    before = list(app.state()["tracks"])
    app.context_menu(*body(app.track("Tone A")), "Duplicate Track")
    copy = app.wait(lambda: [i for i in app.state()["tracks"] if i not in before], "a copy of Tone A")[0]
    n_clips = len(app.props(a).get("clips", []))
    assert len(app.props(copy).get("clips", [])) == n_clips, \
        f"the copy has {app.props(copy).get('clips')} clips, Tone A {n_clips}"
    assert not set(app.props(copy)["clips"]) & set(app.props(a)["clips"]), "its own clips, not shared ones"
    row = next(r for r in app.tracks() if r["id"] == copy)
    app.context_menu(*body(row), "Delete Track")
    app.wait(lambda: app.state()["tracks"] == before, "the copy deleted")
    assert app.box(a) is not None, "Tone A stays"


@test(project=PLAIN, covers=["Track ops"])
def the_header_menu_colours_a_track_and_default_clears_it(app):
    """Right-click > Colour > Red colours Tone A; Colour > Default takes it off; ⌘Z puts Red back."""
    a = app.track("Tone A")["id"]
    app.context_menu(*body(app.track("Tone A")), "Colour", "Red")
    app.wait(lambda: colour_of(app, a) == RED, f"Tone A red (0x{RED:08x})")
    app.context_menu(*body(app.track("Tone A")), "Colour", "Default")
    app.wait(lambda: colour_of(app, a) == 0, "back to the default colour")
    app.key("cmd+z")
    app.wait(lambda: colour_of(app, a) == RED, "undo gave the red back")


# --- Multi-select ------------------------------------------------------------------------------


@test(project=PLAIN, covers=["Multi-select tracks", "Track ops"])
def shift_and_cmd_clicks_select_tracks_and_delete_takes_them_all(app):
    """A click, ⇧-click selects the run, ⌘-click takes one out; Delete Track removes the rest at once."""
    a, b, m = ids_of(app, "Tone A", "Tone B", "Muted")
    select(app, "Tone A")
    app.modclick(*body(app.track("Muted")), "shift")
    app.wait(lambda: selected(app) == {a, b, m}, "⇧-click selected Tone A to Muted")
    app.modclick(*body(app.track("Tone B")), "cmd")
    app.wait(lambda: selected(app) == {a, m}, "⌘-click took Tone B out")
    app.modclick(*body(app.track("Tone B")), "cmd")
    app.wait(lambda: selected(app) == {a, b, m}, "⌘-click put it back")
    app.modclick(*body(app.track("Tone B")), "cmd")
    app.wait(lambda: selected(app) == {a, m}, "and out again")
    app.menu("Track", "Delete Track")
    app.wait(lambda: app.box(a) is None and app.box(m) is None, "Tone A and Muted deleted")
    assert app.box(b) is not None, "Tone B, not selected, stays"
    app.key("cmd+z")
    app.wait(lambda: app.box(a) is not None and app.box(m) is not None, "one undo brought both back")


@test(project=PLAIN, covers=["Multi-select tracks"])
def a_colour_from_the_menu_reaches_the_whole_selection(app):
    """With Tone A and Tone B selected, Colour (selected) > Green on Tone A colours both, not Muted."""
    a, b, m = ids_of(app, "Tone A", "Tone B", "Muted")
    select(app, "Tone A")
    app.modclick(*body(app.track("Tone B")), "cmd")
    app.wait(lambda: selected(app) == {a, b}, "Tone A and Tone B selected")
    app.context_menu(*body(app.track("Tone A")), "Colour (selected)", "Green")
    app.wait(lambda: colour_of(app, a) == GREEN and colour_of(app, b) == GREEN,
             f"both green: {colour_of(app, a):08x} {colour_of(app, b):08x}")
    assert colour_of(app, m) != GREEN, "Muted, not selected, keeps its colour"
    app.key("cmd+z")
    app.wait(lambda: colour_of(app, a) != GREEN and colour_of(app, b) != GREEN, "one undo for both")


# --- In-place editing --------------------------------------------------------------------------


@test(project=PLAIN, covers=["In-place editing", "Track ops"])
def rename_track_types_the_name_over_the_header(app):
    """Track > Rename Track opens a field on the name: Escape keeps the name, Return takes the typed
    one, ⌘Z gives the old one back."""
    a = select(app, "Tone A")
    app.menu("Track", "Rename Track")
    field = app.wait(lambda: app.focused_field(), "a name field with the focus", 8)
    assert (field["value"] or "") == "Tone A", f"the field holds the name: {field['value']!r}"
    app.key("escape")
    app.wait(lambda: not app.focused_field(), "Escape closed the field", 8)
    assert app.props(a)["name"] == "Tone A", app.props(a)["name"]
    app.menu("Track", "Rename Track")
    app.wait(lambda: app.focused_field(), "the field again", 8)
    app.type("Lead")  # the field opens with its text selected: typing replaces it
    app.key("return")
    app.wait(lambda: app.props(a)["name"] == "Lead", "renamed Lead")
    app.wait(lambda: any(t["name"] == "Lead" for t in app.tracks()), "the header shows Lead")
    app.key("cmd+z")
    app.wait(lambda: app.props(a)["name"] == "Tone A", "undo gave the old name back")


@test(project=PLAIN, covers=["In-place editing"])
def a_second_click_on_a_selected_tracks_name_names_it(app):
    """The first click on Tone B's name selects it, the second opens the field there; a blank name
    is refused."""
    b = app.track("Tone B")["id"]
    name = app.track("Tone B")["slots"]["name"]
    app.click_rect(name, 0.3, 0.5)
    app.wait(lambda: selected(app) == {b}, "the first click selected Tone B")
    assert not app.focused_field(), "and opened no field"
    time.sleep(CLICK_APART)
    app.click_rect(name, 0.3, 0.5)
    app.wait(lambda: app.focused_field(), "the second click opened the name field", 8)
    app.type("   ")
    app.key("return")
    app.wait(lambda: not app.focused_field(), "Return closed the field", 8)
    assert app.props(b)["name"] == "Tone B", f"a blank name is refused: {app.props(b)['name']!r}"
    time.sleep(CLICK_APART)
    app.click_rect(app.track("Tone B")["slots"]["name"], 0.3, 0.5)
    app.wait(lambda: app.focused_field(), "the field once more", 8)
    app.type("Bass")
    app.key("return")
    app.wait(lambda: app.props(b)["name"] == "Bass", "renamed Bass")


# --- Resize ------------------------------------------------------------------------------------


@test(project=PLAIN, covers=["Resize + zoom", "Track ops"])
def a_tracks_bottom_edge_resizes_it_and_a_double_click_resets_it(app):
    """Tone A's header's bottom edge dragged 30 px down makes it 30 px taller (kept on the track,
    no undo step); a double click on the edge puts the default height back."""
    a = app.track("Tone A")["id"]
    x, y, w, h = app.track("Tone A")["header"]
    stored = app.props(a).get("heightPx")
    undo_before = app.state()["can_undo"]
    edge = (x + 60, y + h - 2)
    app.drag(edge, (edge[0], edge[1] + 30))
    app.wait(lambda: abs(app.track("Tone A")["header"][3] - (h + 30)) <= 1,
             f"the header {h} px tall became {h + 30}")
    app.wait(lambda: app.props(a).get("heightPx") == stored + 30, f"heightPx {stored} + 30 kept on the track")
    assert app.state()["can_undo"] == undo_before, "a height is view state: no undo step"
    app.double_click(edge[0], edge[1] + 30)
    app.wait(lambda: app.props(a).get("heightPx") == 84, "the default 84 px again")
    app.wait(lambda: abs(app.track("Tone A")["header"][3] - 84) <= 1, "drawn 84 px tall")


# --- Freeze ------------------------------------------------------------------------------------


def no_alert(app, what):
    """Fails, after answering it, if an alert came up: the probe must not be asked under one."""
    if until(lambda: app.find("AXButton", "OK"), 1.5, 0.3):
        texts = [e["value"] for e in app.ax() if e["role"] == "AXStaticText" and e["value"]]
        app.answer_alert("OK")
        raise Failure(f"{what}: an alert came up instead: {texts}")


@test(project=PLAIN, covers=["Freeze / bounce"])
def freeze_track_freezes_and_unfreeze_track_undoes_it(app):
    """Track > Freeze Track renders Tone A and marks it frozen; the menu then offers Unfreeze Track."""
    a = select(app, "Tone A")
    assert not app.props(a).get("frozen")
    app.menu("Track", "Freeze Track")
    no_alert(app, "Freeze Track")
    app.wait(lambda: app.props(a).get("frozen"), "Tone A frozen", 30)
    # Its lane draws the capture as one block, named; a stereo freeze has nothing to fold.
    blocks = app.wait(lambda: [f for f in app.scene()["arrangement"].get("frozen", [])
                               if f["name"] == "Tone A"], "Tone A's frozen block drawn")
    assert blocks[0]["folded"] == 0, f"a stereo freeze folds nothing: {blocks}"
    app.press("AXMenuItem", "Track")
    items = app.wait(lambda: app.menu_items(), "the Track menu open")
    app.key("escape")
    assert "Unfreeze Track" in items and "Freeze Track" not in items, f"the verb follows the state: {items}"
    app.menu("Track", "Unfreeze Track")
    app.wait(lambda: not app.props(a).get("frozen"), "Tone A unfrozen", 10)


@test(project=PLAIN, covers=["Freeze / bounce"])
def undo_after_unfreeze_freezes_the_track_with_its_sound_and_redo_unfreezes_it(app):
    """Edit > Undo after Unfreeze Track brings the frozen block back, not a flag over a live track."""
    a = select(app, "Tone A")
    app.menu("Track", "Freeze Track")
    no_alert(app, "Freeze Track")
    app.wait(lambda: app.props(a).get("frozen"), "Tone A frozen", 30)
    app.menu("Track", "Unfreeze Track")
    app.wait(lambda: not app.props(a).get("frozen"), "Tone A unfrozen", 10)
    app.wait(lambda: not [f for f in app.scene()["arrangement"].get("frozen", [])
                          if f["name"] == "Tone A"], "its frozen block gone")
    app.menu("Edit", "Undo")
    app.wait(lambda: app.props(a).get("frozen"), "Tone A frozen again by the undo", 10)
    app.wait(lambda: [f for f in app.scene()["arrangement"].get("frozen", [])
                      if f["name"] == "Tone A"], "its frozen block drawn from the capture")
    app.menu("Edit", "Redo")
    app.wait(lambda: not app.props(a).get("frozen"), "Tone A unfrozen again by the redo", 10)


@test(project=PLAIN, covers=["Freeze / bounce"])
def freeze_from_the_header_menu_reaches_the_track_clicked(app):
    """Right-click on Tone B's header > Freeze Track freezes Tone B, not another track."""
    a, b = ids_of(app, "Tone A", "Tone B")
    app.context_menu(*body(app.track("Tone B")), "Freeze Track")
    no_alert(app, "Freeze Track from the header")
    app.wait(lambda: app.props(b).get("frozen"), "Tone B frozen", 30)
    assert not app.props(a).get("frozen"), "Tone A left alone"
    app.context_menu(*body(app.track("Tone B")), "Unfreeze Track")
    app.wait(lambda: not app.props(b).get("frozen"), "Tone B unfrozen", 10)


@test(project=PLAIN, covers=["In-place editing"])
def a_click_on_the_headers_numbers_types_the_volume_and_the_pan(app):
    """A click on the dB beside Tone B's fader and on the number beside its pan knob opens a field;
    what is typed is the track's volume (a decimal comma taken) and pan."""
    b = ids_of(app, "Tone B")[0]
    for slot, text, key, want in [("gain_value", "-12,5", "gain", 10 ** (-12.5 / 20)),
                                  ("pan_value", "L25", "pan", -0.25)]:
        app.click(*centre(app.track("Tone B")["slots"][slot]))
        app.wait(lambda: app.focused_field(), f"the field over {slot}", 8)
        app.type(text)
        app.key("return")
        app.wait(lambda: abs(app.props(b).get(key, 0.0) - want) < 1e-3, f"{key} is {want:.3f}")
        time.sleep(CLICK_APART)


@test(project=PLAIN, covers=["In-place editing"])
def the_header_columns_edge_makes_every_header_wider(app):
    """The column's right edge dragged 80 px: every header is 80 px wider, name and fader with it."""
    before = {r["name"]: r for r in app.tracks()}
    x, y, w, h = before["Tone A"]["header"]
    app.drag((x + w - 3, y + h / 2), (x + w + 77, y + h / 2))
    app.wait(lambda: abs(app.track("Tone A")["header"][2] - w - 80) <= 1, "the column 80 px wider")
    for name, r in before.items():
        now = app.track(name)
        for slot in ("name", "fader"):
            grown = now["slots"][slot][2] - r["slots"][slot][2]
            assert abs(grown - 80) <= 1, f"{name}'s {slot} grew {grown} px"
