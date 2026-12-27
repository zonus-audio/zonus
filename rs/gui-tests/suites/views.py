"""The views: zoom, the View menu's panels and toggles, the dock (float, close, reopen, a toolbar
moved by its grip, the layout kept), the tempo map panel, and the waveform displays (coloured,
spectrograms, the waveform colours editor)."""

import json
import os

from harness import Failure, centre, test, until
from suites.settings import restart, ui_json

PLAIN = "audio-plain.zproj"


def ppb(app):
    return app.state()["view"]["pixels_per_beat"]


def shown(app):
    return app.state()["shown"]


def root_props(app):
    return next(b for b in app.boxes("Root"))["props"]


def header_height(app, name):
    return app.track(name)["header"][3]


def add_track(app):
    """⌘T, and the new track's name."""
    before = {b.get("props", {}).get("name") for b in app.boxes("Track")}
    app.key("cmd+t")
    new = app.wait(lambda: [b.get("props", {}).get("name") for b in app.boxes("Track")
                            if b.get("props", {}).get("name") not in before], "⌘T added a track")
    app.wait(lambda: any(t["name"] == new[0] for t in app.tracks()), f"{new[0]} on screen")
    return new[0]


# --- Resize + zoom ---------------------------------------------------------------------------------

@test(covers=["Resize + zoom", "Commands, shortcuts & menus"])
def view_zoom_in_out_and_reset_change_the_timelines_scale(app):
    """View > Zoom > Zoom In (Horizontal) widens a beat, Zoom Out narrows it, Reset Zoom puts it back."""
    base = ppb(app)
    app.menu("View", "Zoom", "Zoom In (Horizontal)")
    wider = app.wait(lambda: (lambda p: p if p > base else None)(ppb(app)), f"a beat wider than {base} px")
    app.menu("View", "Zoom", "Zoom Out (Horizontal)")
    app.menu("View", "Zoom", "Zoom Out (Horizontal)")
    narrower = app.wait(lambda: (lambda p: p if p < base else None)(ppb(app)),
                        f"two zooms out narrower than {base} px (after {wider})")
    app.menu("View", "Zoom", "Reset Zoom")
    app.wait(lambda: abs(ppb(app) - base) < 1e-6, f"Reset Zoom back to {base} px a beat from {narrower}")


@test(covers=["Resize + zoom", "Panels"])
def the_toolbars_zoom_buttons_zoom_the_timeline(app):
    """The main toolbar's zoom buttons do what the View menu's items do."""
    base = ppb(app)
    app.button("Zoom In (Horizontal)")
    app.wait(lambda: ppb(app) > base, f"Zoom In widened a beat from {base} px")
    app.button("Reset Zoom")
    app.wait(lambda: abs(ppb(app) - base) < 1e-6, f"Reset Zoom back to {base} px")
    app.button("Zoom Out (Horizontal)")
    app.wait(lambda: ppb(app) < base, f"Zoom Out narrowed a beat from {base} px")


@test(covers=["Resize + zoom"])
def vertical_zoom_makes_the_lanes_taller_and_reset_puts_them_back(app):
    """View > Zoom > Zoom In (Vertical) makes a track's row taller; Zoom Out shorter; Reset Zoom
    gives back its height."""
    name = add_track(app)
    base = header_height(app, name)
    app.menu("View", "Zoom", "Zoom In (Vertical)")
    taller = app.wait(lambda: (lambda h: h if h > base else None)(header_height(app, name)),
                      f"{name}'s row taller than {base} px")
    app.menu("View", "Zoom", "Reset Zoom")
    app.wait(lambda: abs(header_height(app, name) - base) < 1, f"back to {base} px from {taller}")
    app.menu("View", "Zoom", "Zoom Out (Vertical)")
    app.wait(lambda: header_height(app, name) < base, f"{name}'s row shorter than {base} px")


# --- Panels ---------------------------------------------------------------------------------------

VIEW_PANELS = [
    ("Inspector", "inspector"),
    ("Browser", "browser"),
    ("Routing Matrix", "sendMatrix"),
    ("MIDI Editor", "pianoroll"),
    ("MIDI Events", "eventlist"),
    ("MIDI Keyboard", "midikeyboard"),
    ("FX", "fx"),
]


@test(covers=["Panels", "Commands, shortcuts & menus"])
def each_view_menu_panel_comes_and_goes(app):
    """Each panel item of the View menu shows its panel when it is hidden and hides it when shown."""
    for item, panel in VIEW_PANELS:
        was = panel in shown(app)
        app.menu("View", item)
        app.wait(lambda: (panel in shown(app)) != was, f"View > {item} {'hid' if was else 'showed'} {panel}")
        app.menu("View", item)
        app.wait(lambda: (panel in shown(app)) == was, f"View > {item} again put {panel} back as it was")


@test(covers=["Panels", "TempoMap"])
def the_tempo_map_editor_lists_and_adds_a_tempo_change(app):
    """View > Tempo Map Editor... shows the tempo table; + Add tempo change adds a point to the
    project, and ⌘Z takes it back."""
    app.menu("View", "Tempo Map Editor...")
    app.wait(lambda: "tempoTable" in shown(app), "the tempo table shown")
    points = lambda: len(root_props(app).get("tempoPoints") or [])  # noqa: E731
    before = points()
    app.wait_for("AXButton", "+ Add tempo change")
    app.button("+ Add tempo change")
    app.wait(lambda: points() == before + 1, f"a tempo point more than {before}")
    rows = [e for e in app.ax() if e["role"] == "AXRow" and e["name"]]
    assert len(rows) >= before + 1, f"a row per tempo point: {[r['name'] for r in rows]}"
    app.key("cmd+z")
    app.wait(lambda: points() == before, f"⌘Z back to {before} points")


@test(covers=["Panels", "TempoMap"])
def the_tempo_map_editors_type_flips_a_point_and_its_x_removes_it(app):
    """In View > Tempo Map Editor..., a click on a row's Type flips its point between ramp and
    jump, and a click on its × (the last column) removes the point; the first row has none."""
    app.menu("View", "Tempo Map Editor...")
    app.wait(lambda: "tempoTable" in shown(app), "the tempo table shown")
    points = lambda: root_props(app).get("tempoPoints") or []  # noqa: E731
    app.wait_for("AXButton", "+ Add tempo change")
    app.button("+ Add tempo change")
    app.wait(lambda: len(points()) >= 2, "a second tempo point")
    n = len(points())
    rows = lambda: [e for e in app.ax() if e["role"] == "AXRow" and e["name"] and e["frame"]]  # noqa: E731
    # The columns: # 40, position 170, BPM 96, Type 72, × 32 (tempo_table::COLUMNS).
    row = rows()[1]["frame"]
    y = row[1] + row[3] / 2
    ramp = lambda: bool(points()[1].get("ramp", True))  # noqa: E731  (absent: ramp)
    before = ramp()
    app.click(row[0] + 40 + 170 + 96 + 36, y)
    app.wait(lambda: ramp() != before, "Type flipped the second point")
    app.click(row[0] + 40 + 170 + 96 + 72 + 16, y)
    app.wait(lambda: len(points()) == n - 1, "× removed the second point")


# --- Docking --------------------------------------------------------------------------------------

def window_with(app, role, name):
    """Whether one of the app's windows holds an element of role named name."""
    return lambda w, inside: any(e["role"] == role and e["name"] == name for e in inside)


@test(covers=["Docking"])
def a_floated_panels_window_closed_takes_it_away_and_the_view_menu_brings_it_back(app):
    """Float Mixer gives the mixer a window; the × in its header closes the panel and the window;
    View > Show Mixer shows it again. (A floating panel's window is frameless by design: its dock
    header carries the close button, no title bar does.)"""
    assert "mixer" in shown(app), shown(app)
    app.button("Float Mixer")
    app.wait(lambda: len(app.state()["windows"]) == 2, "the mixer in a window of its own")
    app.wait_for("AXButton", "Dock Mixer")
    app.button("Close Mixer")
    app.wait(lambda: "mixer" not in shown(app), "the mixer closed with its window")
    app.wait(lambda: len(app.state()["windows"]) == 1, "its window gone")
    app.menu("View", "Show Mixer")
    app.wait(lambda: "mixer" in shown(app), "View > Show Mixer brought it back")


@test(covers=["Docking"])
def a_floated_panel_docks_back_into_the_main_window(app):
    """Float Mixer, then Dock Mixer on its tab: one window again, the mixer still shown."""
    app.button("Float Mixer")
    app.wait(lambda: len(app.state()["windows"]) == 2, "the mixer floated")
    app.wait_for("AXButton", "Dock Mixer")
    app.button("Dock Mixer")
    app.wait(lambda: len(app.state()["windows"]) == 1, "docked: one window")
    assert "mixer" in shown(app), shown(app)


def tab_of(app, name):
    """The tab named name in a dock header (whatever role the platform gives a tab); its element."""
    return app.wait(lambda: next((e for e in app.ax() if e["name"] == name and e["frame"]
                                  and e["role"] in ("AXRadioButton", "AXTab")), None),
                    f"the {name} tab", 10)


@test(covers=["Docking"])
def a_secondary_click_on_a_tab_opens_its_menu_and_move_to_new_window_floats_it(app):
    """A right click on the Mixer's tab (C++ `showTabMenu`) opens Move to new window, Move to main
    window and Close, and does not select the tab. Move to new window gives the mixer a window of
    its own; the same menu on the tab there offers Move to main window, which docks it back."""
    assert "mixer" in shown(app), shown(app)
    app.right_click(*centre(tab_of(app, "Mixer")["frame"]))
    app.pick("Move to new window")
    app.wait(lambda: len(app.state()["windows"]) == 2, "the mixer in a window of its own")
    app.wait_for("AXButton", "Dock Mixer")
    app.right_click(*centre(tab_of(app, "Mixer")["frame"]))
    app.pick("Move to main window")
    app.wait(lambda: len(app.state()["windows"]) == 1, "docked back: one window")
    assert "mixer" in shown(app), shown(app)
    app.right_click(*centre(tab_of(app, "Mixer")["frame"]))
    app.pick("Close")
    app.wait(lambda: "mixer" not in shown(app), "Close took the mixer away")


def floating_rect(app):
    """The floating window's rectangle on the screen: x, y, w, h."""
    return next(w["rect"] for w in app.state()["windows"] if w["layout"] != "main")


@test(covers=["Docking"])
def a_floating_windows_edges_dragged_in_stop_at_its_header(app):
    """Float Mixer, then its right edge dragged far left and its bottom edge far up: the window
    shrinks, but no smaller than its header -- 24 px high, a short tab and its pin, dock and close
    buttons wide (the person's report: it went down to a line). AppKit takes a synthetic drag on a
    borderless window's edge, not on its corner (zonus-ui's own macOS checks drag the edge too)."""
    app.button("Float Mixer")
    app.wait(lambda: len(app.state()["windows"]) == 2, "the mixer floated")
    app.wait_for("AXButton", "Dock Mixer")
    x, y, w, h = floating_rect(app)
    app.drag((x + w - 2, y + h / 2), (x + 5, y + h / 2), steps=30)
    app.wait(lambda: floating_rect(app)[2] < w, f"the right edge's drag narrowed it from {w}")
    x, y, w2, _ = floating_rect(app)
    app.drag((x + w2 / 2, y + h - 2), (x + w2 / 2, y + 2), steps=30)
    app.wait(lambda: floating_rect(app)[3] < h, f"the bottom edge's drag lowered it from {h}")
    _, _, w3, h3 = floating_rect(app)
    assert w3 >= 48 + 3 * 24 and h3 >= 24, f"kept as big as its header: {w3} x {h3}"
    assert w3 < w and h3 < h, f"and it did shrink: {w} x {h} -> {w3} x {h3}"


@test(covers=["Docking"])
def a_floating_window_opens_at_its_size_at_the_next_start(app):
    """Float Mixer, its right edge dragged in, then File > Quit Zonus: the next start opens the
    floating mixer as narrow as it was left (C++ `captureWindowBounds` before the layout is saved)."""
    app.button("Float Mixer")
    app.wait(lambda: len(app.state()["windows"]) == 2, "the mixer floated")
    app.wait_for("AXButton", "Dock Mixer")
    x, y, w, h = floating_rect(app)
    app.drag((x + w - 2, y + h / 2), (x + w - 120, y + h / 2), steps=30)
    app.wait(lambda: floating_rect(app)[2] < w - 60, f"the right edge's drag narrowed it from {w}")
    left = floating_rect(app)
    app.menu("File", "Quit Zonus")
    if not until(lambda: app.proc.poll() is not None, 10):
        raise Failure("Quit Zonus did not end the app")
    second = restart(app)
    try:
        second.wait(lambda: len(second.state()["windows"]) == 2, "the mixer's window at the next start")
        again = floating_rect(second)
        assert abs(again[2] - left[2]) <= 2 and abs(again[3] - left[3]) <= 2, \
            f"as it was left: {left} -> {again}"
    finally:
        second.close()


@test(covers=["Docking", "UI backbone"])
def the_dock_layout_is_kept_for_the_next_start(app):
    """A panel closed from its tab is out of the layout ui.json keeps; the next start opens without it."""
    assert "routing" in shown(app), shown(app)
    before = json.dumps(ui_json(app).get("dockLayout"), sort_keys=True)
    app.button("Close Routing")
    app.wait(lambda: "routing" not in shown(app), "routing closed")
    app.wait(lambda: json.dumps(ui_json(app).get("dockLayout"), sort_keys=True) != before,
             "ui.json's dockLayout changed")
    second = restart(app)
    try:
        s = second.state()["shown"]
        assert "routing" not in s, f"routing stays closed at the next start: {s}"
        assert "arrangement" in s and "mixer" in s, s
    finally:
        second.close()


def grips(app):
    return [e for e in app.ax() if e["role"] == "AXSplitter" and (e["name"] or "").startswith("Move ")]


@test(covers=["Docking"])
def a_toolbar_dragged_by_its_grip_moves_and_the_layout_is_kept(app):
    """The main toolbar's grip dragged to the bottom of the main window docks the toolbar there:
    its grip is elsewhere and ui.json's dockLayout records it."""
    found = grips(app)
    if not found:
        raise Failure("no toolbar grip (AXSplitter \"Move ...\") in the tree")
    grip = next((g for g in found if g["name"] == "Move Main"), found[0])
    name = grip["name"]
    before = json.dumps(ui_json(app).get("dockLayout"), sort_keys=True)
    win = app.find("AXWindow")["frame"]
    a = centre(grip["frame"])
    b = (win[0] + win[2] / 2, win[1] + win[3] - 30)
    app.drag(a, b, steps=30)
    moved = app.wait(lambda: (lambda g: g if g and abs(centre(g["frame"])[1] - a[1]) > 40 else None)(
        next((g for g in grips(app) if g["name"] == name), None)), f"{name} away from y {a[1]:.0f}")
    app.wait(lambda: json.dumps(ui_json(app).get("dockLayout"), sort_keys=True) != before,
             f"ui.json's dockLayout changed (the grip now at {moved['frame']})")


# --- UI backbone: the View toggles kept -----------------------------------------------------------

@test(covers=["UI backbone", "Commands, shortcuts & menus"])
def snap_toggled_from_the_view_menu_is_kept_for_the_next_start(app):
    """View > Snap to Grid flips snap, ui.json keeps it, and the next start opens with it so."""
    snap = app.state()["view"]["snap"]
    app.menu("View", "Snap to Grid")
    app.wait(lambda: app.state()["view"]["snap"] != snap, "snap flipped")
    app.wait(lambda: ui_json(app).get("snapEnabled") == (not snap), f"ui.json's snapEnabled is {not snap}")
    second = restart(app)
    try:
        now = second.state()["view"]["snap"]
        assert now == (not snap), f"the next start's snap is {now}, left {not snap}"
    finally:
        second.close()


# --- Spectral waveforms ---------------------------------------------------------------------------

def analyses(app, ext):
    peaks = os.path.join(app.workdir, "projects", PLAIN, "peaks")
    try:
        return [f for f in os.listdir(peaks) if f.endswith("." + ext)]
    except OSError:
        return []


def display(app):
    return root_props(app).get("viewWaveformDisplay", "plain")


@test(project=PLAIN, covers=["Spectral waveforms"])
def spectrograms_are_analysed_into_the_project_and_plain_comes_back(app):
    """View > Waveforms > Spectrograms sets the project's display and analyses its clips into its
    peaks folder; Plain Waveforms puts the display back."""
    assert display(app) == "plain", display(app)
    app.menu("View", "Waveforms", "Spectrograms")
    app.wait(lambda: display(app) == "spectrogram", "the project's display is spectrogram")
    files = app.wait(lambda: analyses(app, "wfs"), "spectrogram analyses (.wfs) in peaks/", timeout=60)
    assert app.clips(), "the clips still on screen"
    app.menu("View", "Waveforms", "Plain Waveforms")
    app.wait(lambda: display(app) == "plain", f"plain again (with {len(files)} analyses kept)")


@test(project=PLAIN, covers=["Spectral waveforms"])
def coloured_waveforms_and_the_colours_editor_change_the_projects_colours(app):
    """View > Waveforms > Waveforms Coloured by Frequency analyses the bands; Waveform Colours...
    opens the project's editor, whose Rising is stored on the project; Escape closes it."""
    app.menu("View", "Waveforms", "Waveforms Coloured by Frequency")
    app.wait(lambda: display(app) == "coloured", "the project's display is coloured")
    app.wait(lambda: analyses(app, "wfb"), "band analyses (.wfb) in peaks/", timeout=60)
    app.menu("View", "Waveforms", "Waveform Colours...")
    rising = app.wait(lambda: next((e for e in app.ax() if e["role"] in ("AXCheckBox", "AXButton")
                                    and e["name"] == "Rising"), None), "the colours editor's Rising")
    hues = root_props(app).get("viewColourHues")
    app.click(*centre(rising["frame"]))
    app.wait(lambda: "rising" in str(root_props(app).get("viewColourHues")),
             f"the project's hues are rising (were {hues!r})")
    app.key("escape")
    if not until(lambda: not any(e["name"] == "Rising" for e in app.ax()), 5, 0.2):
        raise Failure("the colours editor stayed open after Escape")
