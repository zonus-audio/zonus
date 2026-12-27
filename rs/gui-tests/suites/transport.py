"""The transport: play, pause, stop, the playhead's moves, the ruler, the loop, the click and the
read-outs, driven from the transport toolbar, the Transport menu, the keys and the ruler."""

import re
import time

from harness import Failure, Skip, inside, test, until

PLAIN = "audio-plain.zproj"  # 120 BPM 4/4: a bar is 2.0 s; clips end at 2.5 s (A2: 1.5 s + 1.0 s)
TEMPO = "tempo-meter.zproj"  # 100 BPM ramping to 140 at beat 8; markers Verse 1.0 s, Chorus 4.0 s
BAR = 2.0
POSITION = re.compile(r"^\d{3}:\d:\d{3}  \|  \d{2}:\d{2}\.\d{3}$")


def pos(app):
    return app.transport()["position"]


def near(a, b, tol=1e-3):
    return abs(a - b) <= tol


def until_transport(app, test, what, timeout=5.0):
    """Waits for test(transport) to hold; a Failure with the transport last seen if it does not."""
    seen = [None]

    def t():
        seen[0] = app.transport()
        return test(seen[0])
    if not until(t, timeout, 0.05):
        s = seen[0] or {}
        raise Failure(f"{what} (after {timeout} s; last: playing {s.get('playing')}, paused "
                      f"{s.get('paused')}, recording {s.get('recording')}, at {s.get('position', 0):.4f} s)")
    return seen[0]


def at(app, seconds, what, tol=1e-3, timeout=5.0):
    """Waits for the playhead to read seconds."""
    return until_transport(app, lambda t: near(t["position"], seconds, tol),
                           f"{what}: the playhead at {seconds:.3f} s", timeout)


def running_past(app, seconds, timeout=8.0):
    """Waits for the playing playhead to pass seconds."""
    return until_transport(app, lambda t: t["playing"] and t["position"] > seconds,
                           f"playing past {seconds:.2f} s", timeout)


def position_readout(app):
    """The toolbar's position read-out, "BBB:b:TTT  |  MM:SS.mmm"."""
    return next((e["value"] for e in app.ax() if e["role"] == "AXStaticText"
                 and POSITION.match(e["value"] or "")), None)


def ticked(app, menu, item):
    """Whether menu ticks item, read as VoiceOver reads it; the menu closed again."""
    app.press("AXMenuItem", menu)
    e = app.wait(lambda: app.find_menu_item(item), f"{item!r} in the {menu} menu")
    app.key("escape")
    app.wait(lambda: not app.menu_items(), f"the {menu} menu closed")
    return (e.get("value") or "") in ("1", "true")




def x_of(app, seconds):
    """The screen x of a time, from clip A2 (1.5 s) and the zoom: the ruler and the lanes share x."""
    a2 = app.clip("A2")["rect"]
    view = app.state()["view"]
    px_per_sec = view["pixels_per_beat"] * app.transport()["tempo"] / 60.0
    return a2[0] + (seconds - 1.5) * px_per_sec, px_per_sec


def ruler_y(app):
    """Low in the ruler, clear of the signature labels at its top; the ruler sits over the lanes."""
    a = app.scene()["arrangement"]
    r, lanes = a["ruler"], a["lanes"]
    assert abs(r[0] - lanes[0]) <= 2, f"the ruler over the lanes: ruler {r}, lanes {lanes}"
    return inside(r, 0.5, 0.8)[1]


def root(app):
    return app.boxes("Root")[0]["props"]


# --- play, pause, stop -----------------------------------------------------------------------

@test(project=PLAIN, covers=["Transport", "Transport & playback polish"])
def space_plays_and_space_again_pauses_where_it_was(app):
    """Space plays; Space again pauses: not playing, paused, the playhead held where it was."""
    t = app.transport()
    assert not t["playing"] and not t["paused"], t
    app.key("space")
    running_past(app, 0.3)
    app.key("space")
    t = until_transport(app, lambda t: t["paused"] and not t["playing"], "paused after the second Space")
    held = t["position"]
    assert held > 0.3, f"paused after it ran: {held:.3f} s"
    time.sleep(0.3)
    assert near(pos(app), held), f"a paused playhead stays: {held:.4f} s then {pos(app):.4f} s"


@test(project=PLAIN, covers=["Transport", "Transport & playback polish"])
def the_play_button_plays_and_stop_returns_to_where_play_began(app):
    """Next Bar, then Play / Pause from the toolbar; Stop goes back to where play began (the
    default After stop: return to start)."""
    app.button("Next Bar")
    at(app, BAR, "Next Bar")
    app.button("Play / Pause")
    running_past(app, BAR + 0.5)
    app.button("Stop")
    app.wait(lambda: not app.transport()["playing"] and not app.transport()["paused"], "stopped")
    at(app, BAR, "Stop returned to where play began")


@test(project=PLAIN, settings={"ui.json": {"postStopMode": 1}}, covers=["Transport & playback polish"])
def stop_stays_where_it_stopped_when_the_settings_say_stay(app):
    """With Settings > Playback > After stop at Stay, Stop leaves the playhead where it was."""
    app.key("space")
    running_past(app, 0.6)
    app.button("Stop")
    app.wait(lambda: not app.transport()["playing"], "stopped")
    p = pos(app)
    assert p > 0.6, f"the playhead stayed past 0.6 s, not back at the start: {p:.3f} s"
    time.sleep(0.2)
    assert near(pos(app), p), f"and is still: {p:.4f} then {pos(app):.4f}"


@test(project=PLAIN, covers=["Transport & playback polish"])
def a_move_while_paused_is_where_stop_returns_to(app):
    """Paused, Next Bar moves the playhead and re-anchors it: Stop after playing on returns there,
    not to where play first began."""
    app.key("space")
    running_past(app, 0.3)
    app.key("space")
    app.wait(lambda: app.transport()["paused"], "paused")
    app.button("Next Bar")
    at(app, BAR, "Next Bar while paused")
    app.key("space")
    running_past(app, BAR + 0.4)
    app.button("Stop")
    app.wait(lambda: not app.transport()["playing"], "stopped")
    at(app, BAR, "Stop returned to the bar it was moved to while paused, not to 0")


@test(project=PLAIN, covers=["Transport", "Commands, shortcuts & menus"])
def the_transport_menu_plays_and_stops(app):
    """Transport > Play / Pause plays and ticks; Transport > Stop stops."""
    assert not ticked(app, "Transport", "Play / Pause"), "not ticked while stopped"
    app.menu("Transport", "Play / Pause")
    running_past(app, 0.2)
    assert ticked(app, "Transport", "Play / Pause"), "ticked while playing"
    app.menu("Transport", "Stop")
    app.wait(lambda: not app.transport()["playing"], "Transport > Stop stopped it")


@test(project=PLAIN, covers=["Audio device output + real render loop", "Transport"])
def playback_runs_in_real_time_on_the_output_device(app):
    """Playing, the playhead advances as fast as the wall clock: the device's callback renders."""
    texts = [e["value"] or "" for e in app.ax() if e["role"] == "AXStaticText"]
    if any("No audio" in t for t in texts):
        raise Skip(f"no output device here: {[t for t in texts if 'audio' in t.lower()]}")
    app.key("space")
    running_past(app, 0.1)
    p0, w0 = pos(app), time.monotonic()
    app.wait(lambda: time.monotonic() - w0 >= 1.5, "1.5 s of wall clock")
    p1, w1 = pos(app), time.monotonic()
    ratio = (p1 - p0) / (w1 - w0)
    assert 0.85 <= ratio <= 1.15, f"{p1 - p0:.3f} s of playhead in {w1 - w0:.3f} s of wall clock ({ratio:.2f}x)"


# --- moving the playhead ---------------------------------------------------------------------

@test(project=PLAIN, covers=["Transport & playback polish", "Transport"])
def next_and_previous_bar_step_by_a_bar_and_the_readout_follows(app):
    """Next Bar twice is bar 3 (4.0 s), Previous Bar once bar 2; the position read-out says so."""
    app.button("Next Bar")
    at(app, BAR, "first Next Bar")
    app.button("Next Bar")
    at(app, 2 * BAR, "second Next Bar")
    app.button("Previous Bar")
    at(app, BAR, "Previous Bar")
    app.wait(lambda: position_readout(app) == "002:1:000  |  00:02.000",
             "the read-out at bar 2", timeout=10)


@test(project=PLAIN, covers=["Transport & playback polish"])
def the_arrow_keys_step_bars_and_home_and_return_go_back_to_the_start(app):
    """→ → is 4.0 s, ← is 2.0 s; Home goes to 0; Return goes to 0 too."""
    app.key("right")
    app.key("right")
    at(app, 2 * BAR, "→ twice")
    app.key("left")
    at(app, BAR, "←")
    app.key("home")
    at(app, 0.0, "Home")
    app.key("right")
    at(app, BAR, "→ again")
    app.key("return")
    at(app, 0.0, "Return")


@test(project=PLAIN, covers=["Transport & playback polish"])
def return_to_start_from_the_toolbar(app):
    """The Return to Start button puts a moved playhead back at 0."""
    app.button("Next Bar")
    at(app, BAR, "Next Bar")
    app.button("Return to Start")
    at(app, 0.0, "Return to Start")


@test(project=PLAIN, covers=["Transport & playback polish"])
def go_to_end_puts_the_playhead_after_the_last_clip(app):
    """Transport > Go to End: the end of the last clip (A2 ends at 2.5 s)."""
    end = max(b["props"]["startSec"] + b["props"]["lengthSec"] for b in app.boxes("AudioClip"))
    app.menu("Transport", "Go to End")
    at(app, end, "Go to End", tol=2e-3)


@test(project=TEMPO, covers=["Transport & playback polish"])
def option_arrows_step_from_marker_to_marker(app):
    """⌥→ goes to Verse (1.0 s), again to Chorus (4.0 s); ⌥← back to Verse."""
    starts = sorted(m["startSec"] for m in root(app)["markers"])
    assert starts == [1.0, 4.0], starts
    app.key("alt+right")
    at(app, 1.0, "⌥→ to Verse", tol=2e-3)
    app.key("alt+right")
    at(app, 4.0, "⌥→ to Chorus", tol=2e-3)
    app.key("alt+left")
    at(app, 1.0, "⌥← back to Verse", tol=2e-3)


@test(project=TEMPO, covers=["Transport"])
def the_tempo_readout_follows_the_tempo_map_at_the_playhead(app):
    """At 0 the read-out says the project's 100 BPM; at bar 3 (beat 8) the ramp's 140 BPM."""
    app.wait(lambda: app.find("AXStaticText", value="100.0 BPM"), "100.0 BPM at the start", timeout=8)
    app.button("Next Bar")
    app.button("Next Bar")
    if not until(lambda: app.find("AXStaticText", value="140.0 BPM"), 10, 0.3):
        # Known app defect (2026-10-24): the first Next Bar lands at 2.1879 s, a hair before beat 4
        # (read-out 001:4:959), and the second stays there, so beat 8 is never reached.
        tree = app.ax()
        texts = [e["value"] for e in tree if e["role"] == "AXStaticText"
                 and re.search(r"BPM|^\d{3}:\d+:\d{3}", e["value"] or "")]
        raise Failure(f"two Next Bars from 0 should reach beat 8 (4.0377 s, 140.0 BPM); the playhead "
                      f"is at {app.transport()['position']:.6f} s, read-outs {texts}")


@test(project=PLAIN, covers=["Transport", "Transport & playback polish"])
def a_click_on_the_ruler_locates_the_playhead(app):
    """A click on the ruler above A2's start puts the playhead at 1.5 s."""
    app.snap_off()
    x, px_per_sec = x_of(app, 1.5)
    app.click(x, ruler_y(app))
    p = until_transport(app, lambda t: t["position"] > 0, "the click on the ruler moved the playhead")["position"]
    assert abs(p - 1.5) <= 2 / px_per_sec, f"at {p:.4f} s, expected 1.5 s within two pixels"
    assert not app.transport()["playing"], "a locate does not play"


# --- the loop --------------------------------------------------------------------------------

@test(project=PLAIN, covers=["Transport"])
def a_drag_on_the_ruler_sets_a_loop_that_playback_cycles_in(app):
    """A drag on the ruler from 1.5 s to 2.5 s loops there (kept on the project's root); playing
    from 0 reaches it and then stays inside it."""
    app.snap_off()
    x0, px_per_sec = x_of(app, 1.5)
    x1, _ = x_of(app, 2.5)
    y = ruler_y(app)
    app.drag((x0, y), (x1, y))
    t = until_transport(app, lambda t: t["loop"], "looping on after the drag")
    tol = 2 / px_per_sec
    assert abs(t["loop_start"] - 1.5) <= tol and abs(t["loop_end"] - 2.5) <= tol, \
        f"loop {t['loop_start']:.3f}..{t['loop_end']:.3f} s, expected 1.5..2.5"
    r = root(app)
    assert r.get("viewLoopEnabled") is True, f"kept with the project: {r.get('viewLoopEnabled')}"
    assert abs(r["viewLoopStartSec"] - t["loop_start"]) < 1e-3, (r["viewLoopStartSec"], t["loop_start"])
    app.key("space")
    running_past(app, t["loop_start"] + 0.2)
    last = [pos(app)]

    def wrapped():
        p = pos(app)
        back = p < last[0]
        last[0] = p
        return back
    app.wait(wrapped, f"the playhead wrapped back at {t['loop_end']:.2f} s", timeout=4)
    for _ in range(10):
        p = pos(app)
        assert t["loop_start"] - 0.05 <= p <= t["loop_end"] + 0.05, \
            f"inside the loop {t['loop_start']:.2f}..{t['loop_end']:.2f}: {p:.3f} s"
        time.sleep(0.1)


@test(project=PLAIN, covers=["Transport"])
def the_loop_button_switches_cycle_and_the_menu_ticks_it(app):
    """Loop / Cycle on the toolbar switches looping on and off; the Transport menu ticks it and the
    project keeps it."""
    assert not app.transport()["loop"]
    app.button("Loop / Cycle")
    app.wait(lambda: app.transport()["loop"], "looping on")
    assert ticked(app, "Transport", "Loop / Cycle"), "the menu ticks Loop / Cycle"
    assert root(app).get("viewLoopEnabled") is True, root(app).get("viewLoopEnabled")
    app.button("Loop / Cycle")
    app.wait(lambda: not app.transport()["loop"], "looping off")
    assert not ticked(app, "Transport", "Loop / Cycle"), "no tick once off"


# --- the click -------------------------------------------------------------------------------

@test(covers=["Metronome"])
def the_metronome_button_switches_the_click(app):
    """The Metronome button switches the click on and off; the Transport menu ticks it."""
    assert not ticked(app, "Transport", "Metronome"), "off in a fresh installation"
    app.button("Metronome")
    assert app.wait(lambda: ticked(app, "Transport", "Metronome"), "ticked after the button", timeout=8)
    app.menu("Transport", "Metronome")
    app.wait(lambda: not ticked(app, "Transport", "Metronome"), "unticked after the menu item", timeout=8)


@test(settings={"ui.json": {"metronomeEnabled": True}}, covers=["Metronome"])
def the_click_starts_on_when_the_settings_have_it_on(app):
    """ui.json's metronomeEnabled is the click's state at launch."""
    assert ticked(app, "Transport", "Metronome"), "the Transport menu ticks Metronome at launch"
