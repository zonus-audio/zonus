"""Routing: sends on the strips, cables, the strips' IN and OUT pads, the Routing panel, the routing
matrix, the cue mix and multichannel parent feeds.

routing.zproj: Kid 1 and Kid 2 sit in Folder and send to Reverb bus (Kid 1 post-fader at -6 dB,
Kid 2 pre-fader); both are in the VCA. multichannel.zproj: Six (6 channels) and Four (4).
"""

from harness import centre, dock_layout, test, until

from suites.mixer import (
    fader_at, mixer_blank, need, sends, tprops, TALL)

ROUTING = "routing.zproj"
MULTI = "multichannel.zproj"
# The Routing panel tall enough for its title, input, feed and lists.
ROOMY_ROUTING = dock_layout(mixer=0.45, routing=0.75)


def ax_text(app, text, tree=None):
    """The element whose name or value is text, or None."""
    for e in tree or app.ax():
        if e["name"] == text or (e["value"] or "") == text:
            return e
    return None


# --- sends on the strip -----------------------------------------------------------------------

@test(project=ROUTING, settings=TALL, covers=["Sends on the strip"])
def a_send_positions_drag_raises_its_level_in_one_undo_step(app):
    """Kid 1's send position dragged 40 points up raises its send to Reverb bus on the release;
    ⌘Z takes it back."""
    before = sends(app, "Kid 1")[0]["gain"]
    s = app.strip("Kid 1")
    assert s["sends"], f"Kid 1 shows send positions: {s}"
    a = centre(s["sends"][0])
    app.drag(a, (a[0], a[1] - 40))
    after = app.wait(lambda: (lambda g: g if g > before else None)(sends(app, "Kid 1")[0]["gain"]),
                     f"the send above {before}")
    assert after <= 2.0, f"a sane level: {after}"
    app.key("cmd+z")
    app.wait(lambda: abs(sends(app, "Kid 1")[0]["gain"] - before) < 1e-6, "one undo step")


@test(project=ROUTING, settings=TALL, covers=["Sends on the strip", "Sends / aux (REAPER-style)"])
def a_send_positions_menu_mutes_taps_and_removes_the_send(app):
    """The menu of Kid 1's send: Mute send mutes it, Tap > Pre-FX moves its tap, Remove send takes
    it away and ⌘Z brings it back."""
    def send():
        return sends(app, "Kid 1")[0]
    target = send()["target"]
    pos = centre(app.strip("Kid 1")["sends"][0])
    app.context_menu(*pos, "Mute send")
    app.wait(lambda: send()["mute"], f"the send muted: {send()}")
    app.context_menu(*pos, "Tap", "Pre-FX")
    app.wait(lambda: send()["tap"] == 2, f"tapped pre-FX: {send()}")
    app.context_menu(*pos, "Remove send")
    app.wait(lambda: not sends(app, "Kid 1"), "the send removed")
    app.key("cmd+z")
    app.wait(lambda: [s["target"] for s in sends(app, "Kid 1")] == [target], "undo brought it back")


@test(project=ROUTING, settings=TALL, covers=["Sends on the strip"])
def an_empty_send_position_offers_the_tracks_to_send_to(app):
    """A click on Kid 1's empty second send position lists the tracks it may send to; one chosen
    becomes a send."""
    s = app.strip("Kid 1")
    assert len(s["sends"]) >= 2, f"two send positions: {s['sends']}"
    n = len(sends(app, "Kid 1"))
    app.click_rect(s["sends"][1])
    chosen = app.pick(lambda i: i.startswith("Send to ") and "(" not in i, "a track to send to")
    target = app.track_box(chosen[len("Send to "):])["id"]
    app.wait(lambda: len(sends(app, "Kid 1")) == n + 1, f"a send added ({chosen})")
    assert sends(app, "Kid 1")[-1]["target"] == target, sends(app, "Kid 1")
    assert abs(sends(app, "Kid 1")[-1]["gain"] - 1.0) < 1e-6, "at 0 dB"


@test(project=ROUTING, settings=TALL, covers=["Sends / aux (REAPER-style)"])
def a_cable_pulled_from_sr_onto_another_strip_makes_a_send(app):
    """Kid 1's S/R pad dragged onto Kid 2's strip makes a send from Kid 1 to Kid 2."""
    kid2 = app.track_box("Kid 2")["id"]
    assert kid2 not in [s["target"] for s in sends(app, "Kid 1")]
    a = centre(need(app.strip("Kid 1"), "sends_pad"))
    b = fader_at(app.strip("Kid 2"), 0.5)
    app.drag(a, b, steps=30)
    app.wait(lambda: kid2 in [s["target"] for s in sends(app, "Kid 1")], f"Kid 1 sends to Kid 2: {sends(app, 'Kid 1')}")
    assert tprops(app, "Kid 2").get("gain", 1.0) == 1.0, "the landing strip's fader untouched"


# --- the strip's IN and OUT -------------------------------------------------------------------

@test(project=ROUTING, settings=TALL, covers=["Sends / aux (REAPER-style)"])
def the_out_pad_switches_the_feed_into_the_parent_folder(app):
    """Kid 1's OUT pad > Feed parent folder switches its feed into Folder off and on."""
    def feed():
        return tprops(app, "Kid 1").get("masterSend", True)
    assert feed()
    app.click_rect(need(app.strip("Kid 1"), "out_pad"))
    app.pick(lambda i: i == "Feed parent folder", "Feed parent folder")
    app.wait(lambda: not feed(), "the feed off")
    app.key("cmd+z")
    app.wait(feed, "one undo step")


@test(project=ROUTING, covers=["Sends / aux (REAPER-style)"])
def the_headers_out_pad_switches_the_feed_into_the_parent_folder(app):
    """The same from Kid 1's track header: its OUT pad > Feed parent folder switches the feed off."""
    app.click_rect(app.track("Kid 1")["slots"]["output"])
    app.pick("Feed parent folder")
    if not until(lambda: not tprops(app, "Kid 1").get("masterSend", True), 5):
        # Known app defect (2026-10-24): a choice from the HEADER's IN or OUT pad menu is not
        # applied -- the status bar says ": not wired yet" -- while the mixer strip's pads work.
        said = [e["value"] for e in app.ax() if e["role"] == "AXStaticText" and "wired" in (e["value"] or "")]
        raise AssertionError(f"OUT > Feed parent folder on Kid 1's header left masterSend "
                             f"{tprops(app, 'Kid 1').get('masterSend', True)!r} (want False); the status bar says {said}")


@test(project=ROUTING, settings=TALL, covers=["Interactive mixer"])
def the_in_pad_picks_the_tracks_input(app):
    """Kid 1 takes no input; its IN pad > Default (first channels) gives it the default input."""
    assert tprops(app, "Kid 1").get("inputBus") == "(none)", tprops(app, "Kid 1").get("inputBus")
    app.click_rect(need(app.strip("Kid 1"), "in_pad"))
    app.pick(lambda i: i == "Default (first channels)", "Default (first channels)")
    app.wait(lambda: tprops(app, "Kid 1").get("inputBus", "") == "", f"the default input: {tprops(app, 'Kid 1').get('inputBus')!r}")


# --- the Routing panel ------------------------------------------------------------------------

def select_strip(app, name):
    s = app.strip(name)
    app.click_rect(need(s, "name_rect"), 0.3, 0.5)
    app.wait(lambda: app.state()["view"]["selected_tracks"] == [s["id"]], f"{name} selected")


@test(project=ROUTING, settings=ROOMY_ROUTING, covers=["Sends / aux (REAPER-style)", "Panels"])
def the_routing_panel_follows_the_selection_and_its_checkbox_switches_the_feed(app):
    """Selecting Kid 1 titles the Routing panel for it; its Master / parent send checkbox turns
    Kid 1's feed off, one undo step."""
    assert "routing" in app.state()["shown"], app.state()["shown"]
    select_strip(app, "Kid 1")
    app.wait(lambda: ax_text(app, "Routing  -  Kid 1"), "the panel titled for Kid 1")
    box = app.wait_for("AXCheckBox", "Master / parent send")
    x, y, w, h = box["frame"]
    app.click(x + 8, y + h / 2)
    app.wait(lambda: not tprops(app, "Kid 1").get("masterSend", True), "the feed off")
    app.key("cmd+z")
    app.wait(lambda: tprops(app, "Kid 1").get("masterSend", True), "one undo step")
    select_strip(app, "Kid 2")
    app.wait(lambda: ax_text(app, "Routing  -  Kid 2"), "the panel follows to Kid 2")


@test(project=ROUTING, settings=ROOMY_ROUTING, covers=["Panels"])
def the_routing_panels_input_button_picks_the_input(app):
    """The Routing panel's input button on Kid 1 (None) opens the input menu; Default (first
    channels) is taken and the button says so."""
    select_strip(app, "Kid 1")
    box = app.wait_for("AXCheckBox", "Master / parent send")
    tree = app.ax()
    buttons = [e for e in tree if e["role"] == "AXButton" and e["name"] == "None" and e["frame"]]
    assert buttons, "the panel's input button reads None"
    # The input row sits just above the feed's checkbox.
    b = min(buttons, key=lambda e: abs(e["frame"][1] - box["frame"][1]))
    app.click(*centre(b["frame"]))
    app.pick(lambda i: i == "Default (first channels)", "Default (first channels)")
    app.wait(lambda: tprops(app, "Kid 1").get("inputBus", "") == "", "the default input")
    app.wait_for("AXButton", "Default (first channels)")


# --- the routing matrix -----------------------------------------------------------------------

@test(project=ROUTING, covers=["Sends / aux (REAPER-style)", "Panels"])
def view_routing_matrix_shows_and_hides_the_matrix(app):
    """View > Routing Matrix shows the routing matrix panel; again hides it."""
    assert "sendMatrix" not in app.state()["shown"]
    app.menu("View", "Routing Matrix")
    app.wait(lambda: "sendMatrix" in app.state()["shown"], "the matrix shown")
    app.menu("View", "Routing Matrix")
    app.wait(lambda: "sendMatrix" not in app.state()["shown"], "the matrix hidden")


@test(project=ROUTING, settings=TALL, covers=["Sends / aux (REAPER-style)"])
def the_mixers_menu_opens_the_routing_matrix(app):
    """The mixer's own menu > Routing matrix... shows the matrix panel."""
    assert "sendMatrix" not in app.state()["shown"]
    app.context_menu(*mixer_blank(app), "Routing matrix…")
    app.wait(lambda: "sendMatrix" in app.state()["shown"], "the matrix shown")


# --- the cue mix ------------------------------------------------------------------------------

@test(project=ROUTING, settings=TALL, covers=["Sends / aux (REAPER-style)", "Interactive mixer"])
def a_cue_mix_puts_the_faders_on_the_sends_into_the_bus(app):
    """Reverb bus's menu > Mix into Reverb bus puts the bus in the master column; Kid 1's fader
    then moves its send into the bus, not its own gain; the mixer's menu > Back to main mix ends it."""
    app.context_menu(*centre(need(app.strip("Reverb bus"), "name_rect")), "Mix into Reverb bus")
    app.wait(lambda: [s["name"] for s in app.strips() if s["master"]] == ["Reverb bus"],
             "Reverb bus in the master column")
    assert "Master" not in [s["name"] for s in app.strips()], [s["name"] for s in app.strips()]
    own = tprops(app, "Kid 1").get("gain", 1.0)
    sent = sends(app, "Kid 1")[0]["gain"]
    k = app.strip("Kid 1")
    # Up to near the fader's top: well above the send's -6 dB.
    app.drag(fader_at(k, 0.5), fader_at(k, 0.1))
    app.wait(lambda: sends(app, "Kid 1")[0]["gain"] > sent, f"Kid 1's send raised from {sent}")
    assert tprops(app, "Kid 1").get("gain", 1.0) == own, f"Kid 1's own gain untouched: {own}"
    app.context_menu(*mixer_blank(app), "Back to main mix")
    app.wait(lambda: [s["name"] for s in app.strips() if s["master"]] == ["Master"], "the main mix again")
    assert "Reverb bus" in [s["name"] for s in app.strips()], "the bus is a strip again"


# --- multichannel -----------------------------------------------------------------------------

@test(project=MULTI, settings=TALL, covers=["Multichannel tracks"])
def a_six_channel_tracks_out_pad_picks_the_channels_that_feed_the_master(app):
    """Six's OUT pad > Channels > 3/4 sends its channels 3 and 4 to the master; ⌘Z puts back 1/2."""
    def src():
        return tprops(app, "Six").get("parentSrcChannel", 0)
    assert src() == 0 and tprops(app, "Six").get("channels") == 6, tprops(app, "Six")
    app.click_rect(need(app.strip("Six"), "out_pad"))
    title = app.pick(lambda i: i.startswith("Channels "), "Channels (the parent feed's)")
    e = until(lambda: app.find_menu_item("3/4"), 4.0, 0.15)
    assert e, f"no 3/4 under {title}; open: {app.menu_items()}"
    app.click(*centre(e["frame"]))
    app.wait(lambda: src() == 2, f"channels 3/4 feed the master: {tprops(app, 'Six')}")
    app.key("cmd+z")
    app.wait(lambda: src() == 0, "one undo step")


@test(project=MULTI, settings=TALL, covers=["Multichannel tracks"])
def the_out_pad_of_a_track_wider_than_two_offers_its_channels(app):
    """The OUT pad's menu of a track wider than two (Six, Four) offers its parent feed's channels."""
    for name in ("Six", "Four"):
        app.click_rect(need(app.strip(name), "out_pad"))
        items = app.wait(lambda: app.menu_items(), f"{name}'s OUT menu")
        assert any(i.startswith("Channels ") for i in items), f"{name}: {items}"
        assert "Feed master" in items, f"{name}: {items}"
        app.key("escape")
        app.wait(lambda: not app.menu_items(), "the menu closed")
