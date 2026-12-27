"""The mixer: strips, faders, pan, width, mute and solo, read-outs, the mixer's menus, inserts, VCAs.

The mixer is painted, so a test finds its controls through the probe's scene (`app.strip(name)`)
and points at them; the outcome is read from the graph. The default layout gives the mixer a third
of an 800-point window, short for a fader worth dragging: these tests start with a layout of their
own in `ui.json` (`dock_layout()`), the mixer taking about half the window.
"""

import os

from harness import Failure, centre, dock_layout, inside, sine_wav, test, until

PLAIN = "audio-plain.zproj"
ROUTING = "routing.zproj"
CHAINS = "fx-chains.zproj"


TALL = dock_layout()


# --- helpers the routing suite shares -------------------------------------------------------

def tprops(app, name):
    return app.track_box(name).get("props", {})


def gain(app, name):
    return tprops(app, name).get("gain", 1.0)


def pan(app, name):
    return tprops(app, name).get("pan", 0.0)


def sends(app, name):
    return tprops(app, name).get("sends", [])


def master_strip(app):
    found = [s for s in app.strips() if s["master"]]
    if not found:
        raise Failure(f"no master column: {[s['name'] for s in app.strips()]}")
    return found[0]


def need(strip, slot):
    """strip's rectangle for slot; a Failure naming what is shown when it is not on screen."""
    r = strip.get(slot)
    if not r or r[2] <= 0 or r[3] <= 0:
        raise Failure(f"{strip['name']}'s {slot} is not on screen: {r} (strip {strip['strip']})")
    return r


def fader_at(strip, fy):
    """A point on strip's fader, fy down its travel, on the groove (two thirds across)."""
    return inside(need(strip, "fader"), 0.66, fy)


def mixer_blank(app):
    """A point in the mixer on no strip: where a right-click opens the mixer's own menu."""
    mx, my, mw, mh = app.scene()["mixer"]["rect"]
    rects = [s["strip"] for s in app.strips()]

    def free(p):
        return all(not (r[0] - 6 <= p[0] <= r[0] + r[2] + 6 and r[1] <= p[1] <= r[1] + r[3]) for r in rects)
    top = min((r[1] for r in rects), default=my + mh)
    candidates = [(mx + mw * f, my + (top - my) / 2) for f in (0.5, 0.3, 0.7)]
    # Right of the last track strip, left of the master's column.
    tracks = [s["strip"] for s in app.strips() if not s["master"]]
    if tracks:
        last = max(r[0] + r[2] for r in tracks)
        candidates.append((last + 20, my + mh / 2))
    for p in candidates:
        if my + 1 <= p[1] <= my + mh - 1 and mx <= p[0] <= mx + mw and free(p):
            return p
    raise Failure(f"no blank spot in the mixer {[mx, my, mw, mh]} among strips {rects}")




def type_into_field(app, text):
    """Types text into the field a click just opened, and commits it with Return."""
    until(lambda: app.find("AXTextField"), 2.0, 0.1)
    app.type(text)
    app.key("return")


# --- the strips -------------------------------------------------------------------------------

@test(project=PLAIN, settings=TALL, covers=["Interactive mixer"])
def the_mixer_shows_a_strip_per_track_and_the_master_column(app):
    """Opening audio-plain shows Tone A, Tone B and Muted as strips in track order, and Master in
    the master column."""
    strips = app.wait(lambda: app.strips(), "strips on screen")
    names = [s["name"] for s in strips if not s["master"]]
    assert names[:3] == ["Tone A", "Tone B", "Muted"], names
    assert master_strip(app)["name"] == "Master", [s["name"] for s in strips]
    need(master_strip(app), "fader")
    for s in (s for s in strips if not s["master"]):
        for slot in ("fader", "mute", "solo"):
            need(s, slot)
        assert s["id"] == app.track_box(s["name"])["id"], f"{s['name']}: strip {s['id']}"


@test(project=PLAIN, settings=TALL, covers=["Interactive mixer"])
def a_fader_dragged_down_lowers_the_gain_in_one_undo_step(app):
    """Tone A's fader dragged down its travel lowers its gain on the release; ⌘Z takes it back."""
    before = gain(app, "Tone A")
    s = app.strip("Tone A")
    app.drag(fader_at(s, 0.3), fader_at(s, 0.85))
    after = app.wait(lambda: (lambda g: g if g < before else None)(gain(app, "Tone A")),
                     f"Tone A's gain under {before}")
    assert 0.0 <= after < 0.5, f"near the fader's foot: {after}"
    app.key("cmd+z")
    app.wait(lambda: abs(gain(app, "Tone A") - before) < 1e-6, f"one undo put the gain back to {before}")


@test(project=PLAIN, settings=TALL, covers=["Mixer fine-tuning"])
def a_double_click_puts_the_fader_at_0_db_and_the_pan_in_the_centre(app):
    """Tone B sits at -6 dB and L50: a double-click on its fader gives 0 dB, on its pan knob C."""
    assert abs(gain(app, "Tone B") - 0.5) < 1e-6 and abs(pan(app, "Tone B") + 0.5) < 1e-6, tprops(app, "Tone B")
    app.double_click(*fader_at(app.strip("Tone B"), 0.6))
    app.wait(lambda: abs(gain(app, "Tone B") - 1.0) < 1e-6, "Tone B at unity")
    app.double_click(*centre(need(app.strip("Tone B"), "pan")))
    app.wait(lambda: abs(pan(app, "Tone B")) < 1e-6, "Tone B's pan in the centre")


@test(project=PLAIN, settings=TALL, covers=["Mute / solo per strip; **master fader**"])
def the_master_fader_sets_the_masters_gain(app):
    """The master column's fader dragged down lowers the master's gain; the tracks keep theirs."""
    before = gain(app, "Master")
    tracks = {n: gain(app, n) for n in ("Tone A", "Tone B")}
    m = master_strip(app)
    app.drag(fader_at(m, 0.3), fader_at(m, 0.8))
    app.wait(lambda: gain(app, "Master") < before, f"the master under {before}")
    assert {n: gain(app, n) for n in tracks} == tracks, "the tracks' gains untouched"
    app.key("cmd+z")
    app.wait(lambda: abs(gain(app, "Master") - before) < 1e-6, "undo put the master back")


@test(project=PLAIN, settings=TALL, covers=["Mute / solo per strip; **master fader**"])
def m_mutes_and_unmutes_a_strip(app):
    """M on Tone A mutes it and again unmutes it; M on the muted track unmutes it."""
    def muted(name):
        return tprops(app, name).get("muted", False)
    assert not muted("Tone A") and muted("Muted"), (tprops(app, "Tone A"), tprops(app, "Muted"))
    app.click_rect(need(app.strip("Tone A"), "mute"))
    app.wait(lambda: muted("Tone A"), "Tone A muted")
    app.click_rect(need(app.strip("Tone A"), "mute"))
    app.wait(lambda: not muted("Tone A"), "Tone A unmuted")
    app.click_rect(need(app.strip("Muted"), "mute"))
    app.wait(lambda: not muted("Muted"), "Muted unmuted")


@test(project=PLAIN, settings=TALL, covers=["Mute / solo per strip; **master fader**", "Solo modes (solo-safe · exclusive)"])
def s_solos_and_cmd_s_solos_the_track_alone(app):
    """S solos Tone B, S on Tone A adds it; ⌘ on Tone A's S leaves Tone A the only one soloed."""
    def soloed():
        return {n: tprops(app, n).get("soloed", False) for n in ("Tone A", "Tone B")}
    app.click_rect(need(app.strip("Tone B"), "solo"))
    app.wait(lambda: soloed() == {"Tone A": False, "Tone B": True}, "Tone B soloed")
    app.click_rect(need(app.strip("Tone A"), "solo"))
    app.wait(lambda: soloed() == {"Tone A": True, "Tone B": True}, "both soloed")
    app.modclick(*centre(need(app.strip("Tone A"), "solo")), "cmd")
    app.wait(lambda: soloed() == {"Tone A": True, "Tone B": False}, "⌘: Tone A alone")


@test(project=PLAIN, settings=TALL, covers=["Silent tracks greyed"])
def a_mute_or_a_solo_greys_the_silent_tracks(app):
    """M on Tone A greys it in the mixer and the arrangement; S on it, unmuted, greys Tone B instead."""
    names = ("Tone A", "Tone B")

    def greyed():
        return [[n for n in names if of(n)["silenced"]] for of in (app.strip, app.track)]
    assert greyed() == [[], []], greyed()
    app.click_rect(need(app.strip("Tone A"), "mute"))
    app.wait(lambda: greyed() == [["Tone A"]] * 2, "Tone A greyed in both")
    app.click_rect(need(app.strip("Tone A"), "mute"))
    app.wait(lambda: greyed() == [[], []], "nothing greyed")
    app.click_rect(need(app.strip("Tone A"), "solo"))
    app.wait(lambda: greyed() == [["Tone B"]] * 2, "Tone B greyed in both")


@test(project=PLAIN, settings=TALL, covers=["Solo modes (solo-safe · exclusive)"])
def a_right_click_on_s_makes_the_track_solo_safe(app):
    """A right-click on Tone A's S makes it solo-safe without soloing it; ⌘Z takes it back."""
    app.right_click(*centre(need(app.strip("Tone A"), "solo")))
    app.wait(lambda: tprops(app, "Tone A").get("soloSafe"), "Tone A solo-safe")
    assert not tprops(app, "Tone A").get("soloed", False), "not soloed by it"
    app.key("cmd+z")
    app.wait(lambda: not tprops(app, "Tone A").get("soloSafe"), "one undo step")


@test(project=PLAIN, settings=TALL, covers=["Track pan applied in the engine"])
def a_pan_knob_dragged_up_pans_right_in_the_graph(app):
    """Tone A's pan knob dragged 30 points up turns it half way right (R50) on the release."""
    k = centre(need(app.strip("Tone A"), "pan"))
    app.drag(k, (k[0], k[1] - 30))
    p = app.wait(lambda: (lambda v: v if v > 0.1 else None)(pan(app, "Tone A")), "Tone A panned right")
    assert abs(p - 0.5) < 0.1, f"half way right after 30 points: {p}"
    app.key("cmd+z")
    app.wait(lambda: abs(pan(app, "Tone A")) < 1e-6, "one undo step")


@test(project=PLAIN, settings=TALL, covers=["Mixer fine-tuning", "Track pan applied in the engine"])
def a_gain_and_a_pan_are_typed_into_the_read_outs(app):
    """A click on Tone A's gain read-out takes -6 typed; on its pan read-out, L20."""
    r = need(app.strip("Tone A"), "readouts")
    app.click_rect(r, 0.5, 0.25)
    type_into_field(app, "-6")
    g = app.wait(lambda: (lambda v: v if v < 0.99 else None)(gain(app, "Tone A")), "the gain typed")
    assert abs(g - 10 ** (-6 / 20)) < 1e-3, f"-6 dB is {10 ** (-6 / 20):.4f}, got {g}"
    app.click_rect(need(app.strip("Tone A"), "readouts"), 0.5, 0.75)
    type_into_field(app, "L20")
    app.wait(lambda: abs(pan(app, "Tone A") + 0.2) < 1e-4, f"Tone A at L20 (pan {pan(app, 'Tone A')})")


@test(project=PLAIN, settings=TALL, covers=["Pan law options"])
def the_mixers_menu_sets_the_projects_pan_law(app):
    """The mixer's menu > Pan law > -3 dB (constant power) sets the project's law, -6 dB (linear)
    another."""
    def law():
        return app.boxes("Root")[0]["props"].get("panLaw", 0)
    assert law() == 0, law()
    app.context_menu(*mixer_blank(app), "Pan law", "-3 dB (constant power)")
    app.wait(lambda: law() == 1, "the -3 dB law")
    app.context_menu(*mixer_blank(app), "Pan law", "-6 dB (linear)")
    app.wait(lambda: law() == 3, "the -6 dB law")


@test(project=ROUTING, settings=TALL, covers=["Per-track stereo width", "Mixer fine-tuning"])
def the_width_knob_from_sections_widens_live_and_a_double_click_is_100_percent(app):
    """Sections > Width shows the width knob; Kid 1's dragged up 30 points gives 150 %, one undo
    step; a double-click gives 100 %."""
    def width():
        return tprops(app, "Kid 1").get("width", 1.0)
    app.context_menu(*mixer_blank(app), "Sections", "Width")
    k = app.wait(lambda: (lambda r: r if r[2] > 0 and r[3] > 0 else None)(app.strip("Kid 1")["width"]),
                 "the width row shown")
    a = centre(k)
    app.drag(a, (a[0], a[1] - 30))
    w = app.wait(lambda: (lambda v: v if v > 1.01 else None)(width()), "Kid 1 wider")
    assert abs(w - 1.5) < 0.1, f"150 % after 30 points: {w}"
    app.key("cmd+z")
    app.wait(lambda: abs(width() - 1.0) < 1e-6, "one undo step")
    app.drag(a, (a[0], a[1] + 30))
    app.wait(lambda: width() < 0.99, "Kid 1 narrower")
    app.double_click(*centre(app.strip("Kid 1")["width"]))
    app.wait(lambda: abs(width() - 1.0) < 1e-6, f"a double-click: 100 % (width {width()})")


@test(project=PLAIN, settings=TALL, covers=["Mixer fine-tuning"])
def a_strips_right_edge_dragged_makes_it_wider(app):
    """Tone A's right edge dragged 30 points right widens its strip by 30."""
    x, y, w, h = app.strip("Tone A")["strip"]
    app.drag((x + w - 1, y + h / 2), (x + w + 29, y + h / 2))
    got = app.wait(lambda: (lambda r: r if r[2] != w else None)(app.strip("Tone A")["strip"]), "Tone A resized")
    assert abs(got[2] - (w + 30)) <= 2, f"{w} + 30 wide, got {got[2]}"


@test(project=PLAIN, settings=TALL, covers=["Mixer fine-tuning", "Interactive mixer"])
def hide_in_mixer_takes_a_strip_away_and_show_hidden_brings_it_back(app):
    """The strip's menu > Hide in Mixer takes Tone B's strip away (the track stays); the mixer's
    menu > Show 1 hidden track shows it again."""
    app.context_menu(*centre(need(app.strip("Tone B"), "name_rect")), "Hide in Mixer")
    app.wait(lambda: "Tone B" not in [s["name"] for s in app.strips()], "Tone B's strip gone")
    assert app.track_box("Tone B"), "the track is still there"
    assert "Tone B" in [t["name"] for t in app.tracks()], "and in the arrangement"
    app.context_menu(*mixer_blank(app), "Show 1 hidden track")
    app.wait(lambda: "Tone B" in [s["name"] for s in app.strips()], "Tone B shown again")


@test(project=PLAIN, settings=TALL, covers=["Interactive mixer"])
def a_click_on_a_strips_name_selects_its_track(app):
    """A click on Tone B's name selects Tone B alone; ⌘ on Tone A's adds it."""
    b, a = app.strip("Tone B"), app.strip("Tone A")
    app.click_rect(need(b, "name_rect"), 0.3, 0.5)
    app.wait(lambda: app.state()["view"]["selected_tracks"] == [b["id"]], "Tone B alone selected")
    app.modclick(*inside(need(a, "name_rect"), 0.3, 0.5), "cmd")
    app.wait(lambda: sorted(app.state()["view"]["selected_tracks"]) == sorted([a["id"], b["id"]]),
             "Tone A added to the selection")


# --- inserts ----------------------------------------------------------------------------------

def chain_fx(app):
    """The device ids in Chain's FX tree, in the tree's list."""
    tree = tprops(app, "Chain")["fxTrees"][0]
    return list(app.props(tree).get("fx", []))


@test(project=CHAINS, settings=TALL, covers=["Inserts on the strip"])
def the_fx_pads_power_half_bypasses_the_chain(app):
    """The lower half of Chain's FX pad switches the whole chain off and on."""
    def bypassed():
        return tprops(app, "Chain").get("fxChainBypass", False)
    assert not bypassed()
    app.click_rect(need(app.strip("Chain"), "fx"), 0.5, 0.8)
    app.wait(bypassed, "the chain bypassed")
    app.click_rect(need(app.strip("Chain"), "fx"), 0.5, 0.8)
    app.wait(lambda: not bypassed(), "the chain on again")


@test(project=CHAINS, settings=TALL, covers=["Inserts on the strip"])
def an_inserts_menu_bypasses_and_removes_its_device(app):
    """A right-click on Chain's first insert: Bypass flips that device, one undo step; Remove takes
    it out of the chain, and ⌘Z puts it back."""
    def bypass():
        return {b["id"]: b.get("props", {}).get("bypass", False) for b in app.boxes("Device")}
    before = bypass()
    s = app.strip("Chain")
    assert s["inserts"], f"Chain shows insert positions: {s}"
    app.context_menu(*centre(s["inserts"][0]), "Bypass")
    changed = app.wait(lambda: [d for d, v in bypass().items() if before.get(d) != v], "a device's bypass flipped")
    assert len(changed) == 1, f"one device: {changed}"
    app.key("cmd+z")
    app.wait(lambda: bypass() == before, "one undo step")
    fx = chain_fx(app)
    app.context_menu(*centre(app.strip("Chain")["inserts"][0]), "Remove")
    app.wait(lambda: len(chain_fx(app)) == len(fx) - 1, f"one of {len(fx)} devices removed")
    app.key("cmd+z")
    app.wait(lambda: chain_fx(app) == fx, "undo put it back")


@test(project=CHAINS, settings=TALL, covers=["Inserts on the strip", "FX panel"])
def the_last_insert_position_opens_the_tracks_fx_panel(app):
    """Chain has more devices than positions: the last one (+N more) opens Chain's FX panel."""
    s = app.strip("Chain")
    assert len(s["inserts"]) < len(chain_fx(app)), f"{len(s['inserts'])} positions, {len(chain_fx(app))} devices"
    windows = len(app.state()["windows"])
    app.click_rect(s["inserts"][-1])
    app.wait(lambda: len(app.state()["windows"]) > windows, "Chain's FX panel in a window of its own")


# --- VCA groups -------------------------------------------------------------------------------

@test(project=ROUTING, settings=TALL, covers=["Track groups (VCA)"])
def a_vca_fader_rides_the_group_and_coalesce_bakes_it_in(app):
    """The VCA's fader moves the VCA, never its members' own gains; the VCA strip's menu >
    Coalesce VCA Gain bakes its -6 dB into Kid 1 and Kid 2 and returns it to unity."""
    vca = app.strip("VCA")
    assert vca["vca"], vca
    members = {n: gain(app, n) for n in ("Kid 1", "Kid 2")}
    before = gain(app, "VCA")
    app.drag(fader_at(vca, 0.3), fader_at(vca, 0.7))
    app.wait(lambda: gain(app, "VCA") != before, f"the VCA moved from {before}")
    assert {n: gain(app, n) for n in members} == members, "the members' own gains untouched"
    app.key("cmd+z")
    app.wait(lambda: abs(gain(app, "VCA") - before) < 1e-6, "one undo step")
    app.context_menu(*centre(need(app.strip("VCA"), "name_rect")), "Coalesce VCA Gain")
    app.wait(lambda: abs(gain(app, "VCA") - 1.0) < 1e-6, f"the VCA at unity (gain {gain(app, 'VCA')})")
    for n, g in members.items():
        assert abs(gain(app, n) - g * before) < 1e-4, f"{n}: {g} x {before}, got {gain(app, n)}"


@test(project=ROUTING, settings=TALL, covers=["Track groups (VCA)"])
def add_vca_for_the_selected_track_makes_a_group_with_it(app):
    """With Reverb bus selected, the mixer's menu > Add VCA for selected track adds a VCA strip
    whose member Reverb bus is."""
    vcas = {b["id"] for b in app.boxes("Track") if b.get("props", {}).get("isVca")}
    bus = app.strip("Reverb bus")
    app.click_rect(need(bus, "name_rect"), 0.3, 0.5)
    app.wait(lambda: app.state()["view"]["selected_tracks"] == [bus["id"]], "Reverb bus selected")
    app.context_menu(*mixer_blank(app), "Add VCA for selected track")
    new = app.wait(lambda: [b["id"] for b in app.boxes("Track") if b.get("props", {}).get("isVca")
                            and b["id"] not in vcas], "a new VCA track")
    app.wait(lambda: new[0] in tprops(app, "Reverb bus").get("vcaMasters", []),
             f"Reverb bus in the new group {new[0]}")
    app.wait(lambda: any(s["vca"] and s["id"] == new[0] for s in app.strips()), "its strip in the mixer")


@test(covers=["Level metering"])
def a_playing_clips_level_is_what_its_tracks_and_the_outputs_meters_show(app):
    """A 0.5-amplitude sine imported (File > Import Audio or MIDI...) and played with Space: the
    track's meter and the program's meter (the probe's `meters`, the numbers the header, the strip
    and the toolbar draw from) read its peak, 0.5; stopped, their bars fall away while the
    held peak stays for the read-out."""
    wav = sine_wav(os.path.join(app.workdir, "media-in", "level.wav"), seconds=4.0, hz=440, level=0.5)
    before = {b["id"] for b in app.boxes("AudioClip")}
    app.menu("File", "Import Audio or MIDI...")
    app.choose_path(wav)
    clip = app.wait(lambda: next((b for b in app.boxes("AudioClip") if b["id"] not in before), None),
                    "the imported clip", timeout=15)
    track = next(b["id"] for b in app.boxes("Track") if clip["id"] in b.get("props", {}).get("clips", []))
    meters = app.state()["meters"]
    assert max(meters["tracks"][track]["peak"], default=0.0) == 0.0, f"nothing played yet: {meters['tracks'][track]}"
    app.key("space")
    app.wait(lambda: app.transport()["playing"], "playing")
    got = app.wait(lambda: (lambda m: m if m["tracks"][track]["peak"] and m["tracks"][track]["peak"][0] > 0.3 else None)(
        app.state()["meters"]), "the track's meter reading the clip", timeout=8)
    # Peaks only grow while it plays: look once the sine has been through a few blocks.
    until(lambda: app.state()["meters"]["output"]["peak"][0] >= 0.45, 3, 0.1)
    got = app.state()["meters"]
    t, o = got["tracks"][track]["peak"][0], got["output"]["peak"][0]
    assert 0.45 <= t <= 0.55, f"the track's meter holds the sine's peak 0.5: {t}"
    assert 0.45 <= o <= 0.55, f"the program's meter holds it too: {o}"
    app.key("space")
    app.wait(lambda: not app.transport()["playing"], "stopped")
    fell = app.wait(lambda: (lambda m: m if m["tracks"][track]["bar"][0] < 0.05 else None)(app.state()["meters"]),
                    "the bar falling away", timeout=8)
    assert fell["tracks"][track]["peak"][0] >= t, f"the held peak stays for the read-out: {fell['tracks'][track]}"
