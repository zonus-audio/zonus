"""The shell: the main window, its menus, toolbars and panels."""

from harness import centre, test
from suites.plugins import text_matching
from suites.settings import SETTINGS, count_windows, find_in, wait_in


@test(covers=["UI backbone"])
def starts_with_an_untitled_project(app):
    """The app comes up with one window, an untitled project and the default panels."""
    s = app.state()
    assert s["name"] == "Untitled", s["name"]
    assert not s["dirty"], "a fresh project is not modified"
    assert [w["layout"] for w in s["windows"]] == ["main"], s["windows"]
    for panel in ("arrangement", "mixer", "toolbar:main"):
        assert panel in s["shown"], f"{panel} shown by default: {s['shown']}"
    win = app.wait_for("AXWindow")
    assert "Zonus" in win["name"], win["name"]


@test(covers=["Commands, shortcuts & menus"])
def every_menu_of_the_bar_opens(app):
    """Each menu of the menu bar opens on a press and lists its commands."""
    expected = {"File": "Save", "Edit": "Undo", "Track": None, "Plug-in": None, "Transport": None,
                "View": None, "Help": None}
    for name, item in expected.items():
        app.press("AXMenuItem", name)
        items = app.wait(lambda: app.menu_items(), f"the {name} menu opened")
        if item:
            assert item in items, f"{item} in {name}: {items}"
        app.key("escape")
        app.wait(lambda: not app.menu_items(), f"the {name} menu closed")


@test(covers=["Panels", "Commands, shortcuts & menus"])
def show_mixer_from_the_view_menu_hides_and_shows_it(app):
    """View > Show Mixer takes the mixer away and brings it back."""
    assert "mixer" in app.state()["shown"]
    app.menu("View", "Show Mixer")
    app.wait(lambda: "mixer" not in app.state()["shown"], "the mixer hidden")
    app.menu("View", "Show Mixer")
    app.wait(lambda: "mixer" in app.state()["shown"], "the mixer shown again")


@test(covers=["Panels"])
def a_panels_close_button_closes_it(app):
    """The × on the Routing panel's tab closes the panel."""
    assert "routing" in app.state()["shown"]
    app.button("Close Routing")
    app.wait(lambda: "routing" not in app.state()["shown"], "routing closed")


@test(covers=["Docking"])
def float_puts_a_panel_in_its_own_window(app):
    """The float button on a panel's tab gives it a window of its own."""
    app.button("Float FX")
    app.wait(lambda: len(app.state()["windows"]) == 2, "a second window")
    layouts = [w["layout"] for w in app.state()["windows"]]
    assert "main" in layouts and len(set(layouts)) == 2, layouts


@test(covers=["Commands, shortcuts & menus"])
def a_toolbar_button_reaches_its_command(app):
    """The main toolbar's Add Track adds a track."""
    before = len(app.state()["tracks"])
    app.button("Add Track")
    app.wait(lambda: len(app.state()["tracks"]) == before + 1, "a track added")
    assert app.state()["dirty"], "the project is modified"


@test(covers=["Commands, shortcuts & menus"])
def a_shortcut_reaches_its_command(app):
    """⌘T adds a track, as the Track menu's item does."""
    before = len(app.state()["tracks"])
    app.key("cmd+t")
    app.wait(lambda: len(app.state()["tracks"]) == before + 1, "⌘T added a track")


@test(covers=["UI backbone"])
def the_status_bar_names_the_audio_device(app):
    """The status line says which device and rate the engine runs on, or why none."""
    texts = [e["value"] or "" for e in app.ax() if e["role"] == "AXStaticText"]
    assert any("Hz" in t or "No audio" in t for t in texts), texts


@test(covers=["Panels"])
def the_transport_toolbar_names_its_buttons(app):
    """Every transport button is named for assistive technologies and on screen."""
    tree = app.ax()
    for name in ("Play / Pause", "Stop", "Record", "Loop / Cycle", "Metronome", "Return to Start"):
        e = app.find("AXButton", name, tree=tree)
        assert e, f"{name} named"
        x, y = centre(e["frame"])
        win = app.find("AXWindow", tree=tree)["frame"]
        assert win[0] <= x <= win[0] + win[2] and win[1] <= y <= win[1] + win[3], f"{name} inside the window"


@test(covers=["Commands, shortcuts & menus", "Settings window"])
def macros_edit_macros_opens_settings_on_its_macros_tab(app):
    """Macros > Edit Macros... opens the Settings window with its Macros tab in front (C++ openSettings "Macros")."""
    app.menu("Macros", "Edit Macros...")
    app.wait(lambda: count_windows(app, SETTINGS) == 1, "the Settings window opened")
    wait_in(app, SETTINGS, "AXTabGroup")
    tab = app.wait(lambda: (lambda t: t if t and t["frame"][2] > 0 and t["value"] in ("1", "true") else None)(
        find_in(app, SETTINGS, "AXRadioButton", "Macros", shown=False)), "the Macros tab chosen", 6)
    print(f"Macros tab: value {tab['value']!r}, frame {tab['frame']}")


@test(covers=["Commands, shortcuts & menus", "Preset browser"])
def view_browse_presets_shows_the_browsers_presets_tab(app):
    """View > Browse Presets shows the Browser with its Presets tab in front and the list filled."""
    app.menu("View", "Browse Presets")
    app.wait(lambda: "browser" in app.state()["shown"], "the Browser shown")
    tab = app.wait(lambda: (lambda t: t if t and t["frame"][2] > 0 and t["value"] in ("1", "true") else None)(
        next((e for e in app.ax() if e["name"] == "Presets" and e["role"] == "AXRadioButton"), None)),
        "the Presets tab chosen", 6)
    every = text_matching(app, r"^\d+ presets?")
    print(f"Presets tab: value {tab['value']!r}; list says {every!r}")
