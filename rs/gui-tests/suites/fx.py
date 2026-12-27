"""The FX panel and the devices on a chain: the panel following the selected track, its "+", its
blocks, Bypass, Mix and Dry, the tree bar's anchors and return level, chain presets, the device
windows and their header (presets, Browse, sidechain), and the mixer's insert positions.

The FX graph, its tree bar and the mixer are painted, not in the AX tree: the panel's controls that
ARE named (the title, Bypass, the Return and Mix sliders, Edit) say where the graph is, and the
graph's layout is fixed (`zonus-app-core`'s `fx_graph_layout`): the first block's top is CAP_H +
STAGE_GAP = 40 px below the graph's top, 24 px high; an empty chain's one "+" sits in the middle.
"""

import os
import time

from harness import Failure, centre, dock_layout, test, until

PLAIN = "audio-plain.zproj"
FX_CHAINS = "fx-chains.zproj"
ROUTING = "routing.zproj"


# --- the graph ------------------------------------------------------------------------------------

def by_id(app):
    return {b["id"]: b for b in app.graph()["boxes"]}


def track_named(boxes, name):
    found = [b for b in boxes.values() if b["type"] == "Track" and b.get("props", {}).get("name") == name]
    if not found:
        raise Failure(f"no track box named {name!r}")
    return found[0]


def trees_of(app, track, boxes=None):
    """The track's FX tree boxes, in its order (the default tree first)."""
    boxes = boxes or by_id(app)
    return [boxes[t] for t in track_named(boxes, track)["props"].get("fxTrees", []) if t in boxes]


def chain_of(app, track, boxes=None):
    """The device ids on the track's chain: every tree's, in each tree's `fx` order."""
    boxes = boxes or by_id(app)
    return [d for t in trees_of(app, track, boxes) for d in t["props"].get("fx", [])]


def first_leaf(node):
    """The first device of an `fxTree` layout value: where the first block is drawn."""
    if not isinstance(node, dict):
        return None
    if node.get("k") == 0:
        return node.get("d")
    for c in node.get("c", []):
        d = first_leaf(c)
        if d:
            return d
    return None


def devwin(device):
    """The layout id of a device's window (`device_windows::window_id_for`)."""
    return "devwin-" + device.replace("-", "").lower()


def layouts(app):
    return [w["layout"] for w in app.state()["windows"]]


def wait_window(app, device, timeout=8.0):
    """Waits for the device's window; a Failure naming the windows there are, if not."""
    want, seen = devwin(device), []

    def there():
        seen[:] = layouts(app)
        return want in seen
    if not until(there, timeout, 0.2):
        raise Failure(f"no window {want} after {timeout} s; windows {seen}")


# --- the pointer on the things a person points at ---------------------------------------------------

def select_track(app, name):
    """A click on the track header's name, as a person selects a track."""
    row = app.track(name)
    app.click_rect(row["slots"]["name"], 0.5, 0.5)
    app.wait(lambda: app.state()["view"]["selected_tracks"] == [row["id"]], f"{name} selected")
    return row["id"]


def fx_title(app, name, timeout=10.0):
    """Waits for the FX panel's title to name the track."""
    return app.wait_for("AXStaticText", value=f"FX  -  {name}", timeout=timeout)


def fx_geometry(app, track):
    """Where the FX panel's painted parts are, from its named controls: the content's left (the
    title's) and right (Bypass's), the tree bar's row (the Return slider's), the graph's top and
    bottom (above Edit's row, which is laid out -- empty -- even while Edit and Remove are hidden,
    under the caption row over the Mix slider)."""
    title = fx_title(app, track)
    tree = app.ax()
    bypass = app.find("AXCheckBox", "Bypass", tree=tree)
    ret = app.find("AXSlider", "Return", tree=tree)
    mix = app.find("AXSlider", "Mix", tree=tree)
    edit = app.find("AXButton", "Edit", tree=tree)
    if not (bypass and ret and mix):
        raise Failure(f"the FX panel's controls: Bypass {bypass}, Return {ret}, Mix {mix}")
    left = title["frame"][0]
    right = bypass["frame"][0] + bypass["frame"][2]
    bar_y = centre(ret["frame"])[1]
    top = bar_y + 11 + 4
    if edit and edit["frame"][3] > 0 and edit["frame"][1] > top:
        bottom = edit["frame"][1] - 4
    else:
        bottom = centre(mix["frame"])[1] - 11 - 4 - 18 - 4 - 24 - 4
    return {"left": left, "right": right, "bar_y": bar_y, "top": top, "bottom": bottom,
            "return": ret["frame"], "mix": mix["frame"]}


def first_block_point(g):
    """Inside the first block, left of its badges: 50 px in, 52 px down the graph."""
    return g["left"] + 50, g["top"] + 52


def empty_plus_point(g):
    """An empty chain's one "+", in the middle of the graph (`GraphLayout::new`)."""
    return (g["left"] + g["right"]) / 2, (g["top"] + g["bottom"]) / 2


def drag_slider_left(app, frame, to=0.25):
    """A horizontal slider's thumb at its right end (a full value), dragged to `to` of its width."""
    x, y, w, h = frame
    app.drag((x + w - 3, y + h / 2), (x + w * to, y + h / 2), steps=12)




def undo(app):
    app.menu("Edit", "Undo")


def plugin_menu(app, *path):
    """Plug-in > path: a click on each item; past the screen's edge, its title typed instead
    (the menu's type-select) and Return."""
    app.press("AXMenuItem", "Plug-in")
    for item in path:
        e = until(lambda: app.find_menu_item(item), 4.0, 0.15)
        if e:
            app.click(*centre(e["frame"]))
        else:
            app.type(item)
            app.key("return")
    time.sleep(0.3)


ALERT_BUTTONS = ("Remove from Chain", "OK", "Later")


def ax_windows(app):
    """How many windows the AX tree shows (the probe's count is not safe while an alert may come)."""
    return sum(1 for e in app.ax() if e["role"] == "AXWindow")


def window_or_alert(app, windows=2, timeout=10.0):
    """After an action that opens a window -- or, on a stand-in, an alert: the AX tree only, since
    the probe must not be asked while an alert is up. A Failure (the alert answered) on an alert."""
    def look():
        tree = app.ax()
        for b in ALERT_BUTTONS:
            if app.find("AXButton", b, tree=tree):
                return ("alert", b, [e["value"] for e in tree if e["role"] == "AXStaticText" and e["value"]][:6])
        if sum(1 for e in tree if e["role"] == "AXWindow") >= windows:
            return ("window",)
        return None
    seen = until(look, timeout, 0.3)
    if seen and seen[0] == "alert":
        app.answer_alert(seen[1] if seen[1] != "Remove from Chain" else "Close")
        raise Failure(f"an alert instead of a window: {seen[2]}")
    if not seen:
        raise Failure(f"no window opened in {timeout} s")


def add_built_in(app, name="Compressor"):
    """Plug-in > Add <name> to selected track; its new device's id, its window up."""
    before = set(b["id"] for b in app.boxes("Device"))
    n = ax_windows(app)
    plugin_menu(app, f"Add {name} to selected track")
    window_or_alert(app, n + 1)
    new = app.wait(lambda: [b["id"] for b in app.boxes("Device") if b["id"] not in before], f"{name} added")
    assert len(new) == 1, f"one device added: {new}"
    return new[0]


def open_first_block_window(app, track):
    """A double click on the chain's first block: its device's window up. The device's id."""
    g = fx_geometry(app, track)
    tree = trees_of(app, track)[0]["props"]
    device = first_leaf(tree.get("fxTree")) or tree["fx"][0]
    app.double_click(*first_block_point(g))
    wait_window(app, device)
    # The probe lists the window before the AX tree has its header.
    app.wait_for("AXButton", "Browse", timeout=8)
    return device


# --- the panel ------------------------------------------------------------------------------------

@test(project=PLAIN, covers=["FX panel"])
def the_fx_panel_follows_the_selected_track(app):
    """With nothing selected the panel says so; a click on a track's name shows that track's chain."""
    assert "fx" in app.state()["shown"], app.state()["shown"]
    app.wait_for("AXStaticText", value="No track selected")
    select_track(app, "Tone A")
    fx_title(app, "Tone A")
    tree = app.ax()
    assert app.find("AXButton", "Preset", tree=tree), "Preset shown for a track"
    # Bypass latches: a toggle, not a push button.
    assert app.find("AXCheckBox", "Bypass", tree=tree), "Bypass shown for a track"
    assert app.find("AXSlider", "Return", tree=tree), "the tree bar's Return level"
    select_track(app, "Tone B")
    fx_title(app, "Tone B")


@test(project=FX_CHAINS, covers=["FX panel"])
def bypass_latches_the_whole_chain_and_one_undo_takes_it_back(app):
    """Bypass in the panel's header sets the track's chain bypass; Edit > Undo clears it."""
    t = select_track(app, "Chain")
    fx_title(app, "Chain")
    assert not app.props(t).get("fxChainBypass", False), app.props(t)
    app.press("AXCheckBox", "Bypass")
    app.wait(lambda: app.props(t).get("fxChainBypass") is True, "the chain bypassed")
    undo(app)
    app.wait(lambda: not app.props(t).get("fxChainBypass", False), "undo un-bypassed it")


@test(project=PLAIN, covers=["FX panel", "Add + edit plugins from the UI", "Per-device UI"])
def the_plus_of_an_empty_chain_inserts_the_typed_device_and_opens_it(app):
    """The "+" of an empty chain opens the plug-in browser; a typed name and Return insert that
    device on the track, its window opens, and one undo takes it out."""
    select_track(app, "Tone A")
    g = fx_geometry(app, "Tone A")
    assert chain_of(app, "Tone A") == [], chain_of(app, "Tone A")
    n = ax_windows(app)
    app.click(*empty_plus_point(g))
    app.type("Compressor")
    app.key("return")
    window_or_alert(app, n + 1)
    added = app.wait(lambda: chain_of(app, "Tone A"), f"a device on Tone A (the + at {empty_plus_point(g)}, {g})")
    assert len(added) == 1, added
    p = app.props(added[0])
    what = (p.get("deviceId") or "") + (p.get("pluginId") or "")
    assert "ompressor" in what, f"the typed one: {p}"
    wait_window(app, added[0])
    undo(app)
    app.wait(lambda: chain_of(app, "Tone A") == [], "one undo took it out")


@test(project=FX_CHAINS, covers=["FX panel"])
def a_clicked_block_is_edited_by_the_strips_mix_and_dry(app):
    """A click on the first block selects it; the Mix slider dragged lowers its mix, Dry mutes its
    dry half -- each on the device's box."""
    select_track(app, "Chain")
    g = fx_geometry(app, "Chain")
    device = first_leaf(trees_of(app, "Chain")[0]["props"]["fxTree"])
    before = app.props(device)
    assert before.get("mix") == 1.0 and not before.get("dryMute"), before
    app.click(*first_block_point(g))
    mix = app.wait(lambda: (lambda e: e if e and e["enabled"] else None)(app.find("AXSlider", "Mix")),
                   "the Mix slider live for the selected block", 10)
    drag_slider_left(app, mix["frame"])
    app.wait(lambda: app.props(device).get("mix", 1.0) < 0.6,
             f"the mix lowered (props {app.props(device).get('mix')})")
    # Dry latches: a toggle, as Bypass is.
    app.press("AXCheckBox", "Dry")
    app.wait(lambda: app.props(device).get("dryMute") is True, "the dry muted")


def running_blocks(app):
    """The docked FX panel's blocks that are real devices (a stand-in draws no badges), top first,
    each with the screen rectangles of its badges (the probe's `scene.fx`)."""
    fx = app.scene().get("fx") or {}
    return sorted((b for b in fx.get("blocks", []) if not b["stand_in"]), key=lambda b: b["rect"][1])


@test(project=FX_CHAINS, covers=["Per-block mute dry"])
def the_d_badge_on_a_block_mutes_its_dry_and_one_undo_takes_it_back(app):
    """The D badge drawn on the first block, clicked with the pointer, sets that device's dryMute;
    Edit > Undo clears it. The compressor's block is found by name where the panel draws it, not by
    its strip."""
    select_track(app, "Chain")
    fx_title(app, "Chain")
    blocks = app.wait(lambda: running_blocks(app), "the panel's blocks drawn (probe scene.fx)", 10)
    found = [b for b in blocks if "compressor" in b["name"].lower()]
    if not found:
        raise Failure(f"no block named like the compressor on the Chain track; blocks drawn: {[b['name'] for b in blocks]}")
    block = found[0]
    device = block["device"]
    assert not app.props(device).get("dryMute"), app.props(device)
    app.click_rect(block["dry"], 0.5, 0.5)
    app.wait(lambda: app.props(device).get("dryMute") is True,
             f"the D badge muted {block['name']!r}'s dry (props {app.props(device)})")
    flags = {k: app.props(device).get(k) for k in ("muted", "soloed", "bypass")}
    assert not any(flags.values()), f"only the dry changed, not the other badges: {flags}"
    undo(app)
    app.wait(lambda: not app.props(device).get("dryMute"), "one undo cleared the dry mute")


@test(project=FX_CHAINS, covers=["FX panel"])
def remove_takes_the_selected_block_out_in_one_undo_step(app):
    """Remove under the graph takes the selected block off the chain; Edit > Undo brings it back."""
    select_track(app, "Chain")
    g = fx_geometry(app, "Chain")
    chain = chain_of(app, "Chain")
    device = first_leaf(trees_of(app, "Chain")[0]["props"]["fxTree"])
    app.click(*first_block_point(g))
    app.wait(lambda: (lambda e: e and e["enabled"])(app.find("AXButton", "Remove")), "Remove live", 10)
    app.button("Remove")
    app.wait(lambda: device not in chain_of(app, "Chain"), f"{device} removed from {chain}")
    assert app.box(device) is None, "its box gone"
    undo(app)
    app.wait(lambda: chain_of(app, "Chain") == chain, "one undo put it back where it was")


@test(project=PLAIN, covers=["FX panel"])
def a_tracks_fx_pad_opens_its_own_panel_in_a_window_and_closes_it(app):
    """The FX half of a header's pad opens the track's own FX panel in a window; again, it goes."""
    row = app.track("Tone A")
    pad = row["slots"].get("fx")
    if not pad:
        raise Failure(f"no FX pad on the header: {sorted(row['slots'])}")
    n = len(app.state()["windows"])
    app.click_rect(pad, 0.25, 0.5)
    app.wait(lambda: len(app.state()["windows"]) == n + 1, f"a window of its own ({layouts(app)})")
    app.click_rect(pad, 0.25, 0.5)
    app.wait(lambda: len(app.state()["windows"]) == n, f"put away ({layouts(app)})")


# --- the tree bar ---------------------------------------------------------------------------------

@test(project=PLAIN, covers=["Parallel FX trees anchored by a tap↔return pair"])
def the_tree_menu_moves_the_return_and_the_default_tree_stays(app):
    """A right-click on the default tree's chip: Return > Post-fader anchors its return there, the
    tap kept; the menu says the default tree cannot be removed."""
    select_track(app, "Tone A")
    g = fx_geometry(app, "Tone A")
    tree = trees_of(app, "Tone A")[0]
    assert (tree["props"].get("tap", 0), tree["props"].get("return", 0)) == (0, 0), tree["props"]
    chip = (g["left"] + 15, g["bar_y"])
    # The removal first: a chip labelled "pre-pan -> post-fader" no longer fits a default-width
    # panel's bar, which then leaves it out (as C++ did) until the panel is wider.
    app.right_click(*chip)
    items = app.wait(lambda: app.menu_items(), "the tree menu open", 10)
    assert any(i.startswith("Remove") and "cannot" in i for i in items), f"the default tree is not removable: {items}"
    app.key("escape")
    app.wait(lambda: not app.menu_items(), "the tree menu shut", 5)
    app.context_menu(*chip, "Return", "Post-fader")
    app.wait(lambda: app.props(tree["id"]).get("return") == 2,
             f"the return post-fader (props {app.props(tree['id'])})")
    assert app.props(tree["id"]).get("tap", 0) == 0, "the tap kept pre-pan"
    undo(app)
    app.wait(lambda: app.props(tree["id"]).get("return", 0) == 0, "one undo step")


@test(project=PLAIN, covers=["Parallel FX trees anchored by a tap↔return pair"])
def the_tree_bars_plus_adds_a_tree_anchored_pre_pan(app):
    """The tree bar's "+" after the chips adds a second tree, an insert at pre-pan, and shows it;
    one undo takes it away."""
    select_track(app, "Tone A")
    g = fx_geometry(app, "Tone A")
    before = [t["id"] for t in trees_of(app, "Tone A")]
    # The "+" sits after the chips, whose width is the label's: swept across the bar, left of the
    # Return label, until a tree appears. A click on the shown tree's own chip does nothing.
    limit = g["return"][0] - g["left"] - 45
    hit = None
    for dx in range(40, int(limit), 6):
        app.click(g["left"] + dx, g["bar_y"])
        if len(trees_of(app, "Tone A")) > len(before):
            hit = dx
            break
    trees = trees_of(app, "Tone A")
    assert hit is not None, f"no '+' found on the tree bar from {g['left'] + 40} to {g['left'] + limit}: {g}"
    assert len(trees) == len(before) + 1, [t["id"] for t in trees]
    new = trees[-1]["props"]
    assert (new.get("tap", 0), new.get("return", 0)) == (0, 0), f"a pre-pan insert: {new}"
    undo(app)
    app.wait(lambda: [t["id"] for t in trees_of(app, "Tone A")] == before, "one undo took it away")


@test(project=PLAIN, covers=["Parallel FX trees anchored by a tap↔return pair", "FX panel"])
def the_return_slider_sets_the_shown_trees_level(app):
    """The Return slider beside the tree bar, dragged down, lowers the shown tree's return level."""
    select_track(app, "Tone A")
    g = fx_geometry(app, "Tone A")
    tree = trees_of(app, "Tone A")[0]["id"]
    assert app.props(tree).get("wet", 1.0) == 1.0, app.props(tree)
    drag_slider_left(app, g["return"])
    app.wait(lambda: app.props(tree).get("wet", 1.0) < 0.6, f"the level lowered: {app.props(tree)}")


# --- chain presets --------------------------------------------------------------------------------

@test(project=FX_CHAINS, covers=["FX-chain presets"])
def a_chain_exported_from_the_preset_menu_imports_onto_another_track(app):
    """Preset > Export Chain... writes the chain to a file; on a new track, Preset > Import
    Chain... of that file gives it the same devices in the same order, in one undo step.
    (Save Chain... is left out: it writes into the user's own presets folder.)"""
    select_track(app, "Chain")
    boxes = by_id(app)
    kinds = [boxes[d]["props"].get("deviceId") for d in chain_of(app, "Chain", boxes)]
    app.button("Preset")
    app.pick("Export Chain\u2026")
    target = os.path.join(app.workdir, "chains", "exported.fxchain")
    os.makedirs(os.path.dirname(target), exist_ok=True)
    app.choose_path(target, confirm=("Save", "Export"))
    app.wait(lambda: os.path.isfile(target), f"{target} written", 8)

    tracks = app.state()["tracks"]
    app.key("cmd+t")
    new = app.wait(lambda: [t for t in app.state()["tracks"] if t not in tracks], "a new track")[0]
    name = app.props(new)["name"]
    select_track(app, name)
    fx_title(app, name)
    app.button("Preset")
    app.pick("Import Chain\u2026")
    app.choose_path(target)
    got = app.wait(lambda: chain_of(app, name), f"the chain on {name}", 8)
    boxes = by_id(app)
    assert [boxes[d]["props"].get("deviceId") for d in got] == kinds, f"{got} vs {kinds}"
    undo(app)
    app.wait(lambda: chain_of(app, name) == [], "one undo emptied it again")


# --- device windows -------------------------------------------------------------------------------

@test(project=FX_CHAINS, covers=["Per-device UI"])
def a_double_clicked_block_opens_its_devices_window(app):
    """A double click on a block opens its device's window, beside the main one."""
    select_track(app, "Chain")
    device = open_first_block_window(app, "Chain")
    assert app.wait_for("AXButton", "Browse"), "the device header's Browse"
    assert devwin(device) in layouts(app)


@test(project=FX_CHAINS, covers=["Per-device UI", "FX panel"])
def edit_opens_the_selected_blocks_window(app):
    """Edit under the graph opens the selected block's device window."""
    select_track(app, "Chain")
    g = fx_geometry(app, "Chain")
    device = first_leaf(trees_of(app, "Chain")[0]["props"]["fxTree"])
    app.click(*first_block_point(g))
    app.wait(lambda: (lambda e: e and e["enabled"])(app.find("AXButton", "Edit")), "Edit live", 10)
    app.button("Edit")
    wait_window(app, device)


@test(project=FX_CHAINS, covers=["Per-device UI", "Preset browser", "Browser"])
def browse_in_a_device_window_shows_its_presets_in_the_browser(app):
    """Browse in the compressor's window shows the Browser's Presets, that device's alone."""
    select_track(app, "Chain")
    open_first_block_window(app, "Chain")
    assert "browser" not in app.state()["shown"]
    app.button("Browse")
    app.wait(lambda: "browser" in app.state()["shown"], "the Browser shown")
    count = app.wait(
        lambda: next((e["value"] for e in app.ax() if e["role"] == "AXStaticText"
                      and " preset" in (e["value"] or "") and "device" in (e["value"] or "")), None),
        "the presets' count", 10)
    assert "1 device" in count and not count.startswith("0 "), f"one device's presets: {count!r}"


@test(project=FX_CHAINS, covers=["Per-device UI", "Preset browser"])
def a_factory_preset_from_the_device_header_applies_in_one_step(app):
    """The preset button in the compressor's header lists its factory presets; Gentle Glue
    chosen names the device's preset, and one undo takes it back."""
    select_track(app, "Chain")
    device = open_first_block_window(app, "Chain")
    before = app.props(device).get("presetName", "")
    tree = app.ax()
    browse = app.find("AXButton", "Browse", tree=tree)
    # The preset button is the header's first, left of Browse on its row.
    row = [e for e in tree if e["role"] == "AXButton" and e["frame"] and abs(centre(e["frame"])[1] - centre(browse["frame"])[1]) < 6
           and e["frame"][0] < browse["frame"][0]]
    if not row:
        raise Failure(f"no preset button left of Browse at {browse['frame']}")
    button = max(row, key=lambda e: e["frame"][0])
    app.click(*centre(button["frame"]))
    app.pick("Gentle Glue")
    app.wait(lambda: app.props(device).get("presetName") == "Gentle Glue",
             f"the preset applied (was {before!r}, button {button['name']!r})")
    undo(app)
    # Undo of a key the box did not have leaves it null, not absent.
    app.wait(lambda: (app.props(device).get("presetName") or "") == (before or ""),
             f"one undo step (presetName {app.props(device).get('presetName')!r}, was {before!r})")


@test(project=ROUTING, covers=["Sidechain", "Per-device UI"])
def a_compressors_sidechain_is_fed_from_the_track_its_header_names(app):
    """A compressor added to Kid 1: its header's Sidechain button lists the other tracks; Kid 2
    chosen feeds the device's sidechain from Kid 2."""
    select_track(app, "Kid 1")
    device = add_built_in(app, "Compressor")
    kid2 = app.track_box("Kid 2")["id"]
    button = app.wait(lambda: next((e for e in app.ax() if e["role"] == "AXButton"
                                    and (e["name"] or "").startswith("Sidechain")), None),
                      "the header's Sidechain button", 10)
    assert "None" in button["name"] or "none" in button["name"], f"nothing feeds it yet: {button['name']!r}"
    app.click(*centre(button["frame"]))
    app.pick("Kid 2")
    app.wait(lambda: app.props(device).get("sidechainSource") == kid2,
             f"fed from Kid 2 ({kid2}): {app.props(device).get('sidechainSource')!r}")


# --- the mixer's inserts --------------------------------------------------------------------------

@test(project=FX_CHAINS, settings=dock_layout(), covers=["Per-device UI"])
def a_mixer_insert_opens_its_device_and_its_menu_bypasses_it(app):
    """A click on the Chain strip's first insert opens that device's window; its right-click menu's
    Bypass bypasses it in one undo step."""
    strip = app.strip("Chain")
    if not strip["inserts"]:
        raise Failure(f"the Chain strip shows no insert positions (strip {strip['strip']}): the mixer is too short")
    device = first_leaf(trees_of(app, "Chain")[0]["props"]["fxTree"])
    app.click_rect(strip["inserts"][0])
    wait_window(app, device)
    assert not app.props(device).get("bypass"), app.props(device)
    app.context_menu(*centre(app.strip("Chain")["inserts"][0]), "Bypass")
    app.wait(lambda: app.props(device).get("bypass") is True, "bypassed from the insert's menu")
    undo(app)
    app.wait(lambda: not app.props(device).get("bypass"), "one undo step")
