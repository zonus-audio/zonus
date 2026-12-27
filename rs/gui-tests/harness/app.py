"""The real Zonus app, started for one test and driven as a person drives it.

Each test gets its own process, its own settings folder (`ZONUS_SETTINGS_DIR`: the user's own
settings, which the C++ app shares, are never touched), its own preset root
(`ZONUS_USER_PRESET_ROOT`) and its own probe socket
(`ZONUS_TEST_PROBE`, `crates/zonus/src/gui_probe.rs`). Input goes through the OS: AXPress on what the
accessibility tree names, and CGEvent pointer and keys at screen points the tree or the probe gives.
"""

import json
import os
import shutil
import signal
import socket
import subprocess
import tempfile
import time

from . import ctl


class Failure(AssertionError):
    """A check that did not hold, with what was seen."""


def until(test, timeout=5.0, interval=0.05):
    """test's value once it is truthy, asked every interval seconds; its last value after timeout.
    Tests wait for what they expect to see, never for a fixed time."""
    end = time.monotonic() + timeout
    while True:
        v = test()
        if v or time.monotonic() >= end:
            return v
        time.sleep(interval)


def centre(rect):
    x, y, w, h = rect
    return x + w / 2, y + h / 2


def inside(rect, fx=0.5, fy=0.5):
    """A point at fractions fx, fy across rect."""
    x, y, w, h = rect
    return x + w * fx, y + h * fy


def free_point(rect, slots, height=None):
    """The point of rect (x, y, w, h) farthest from every slot rect and from rect's own edges:
    the header's own ground. A Failure when none is 4 px clear of everything."""
    x, y, w, h = rect
    h = min(h, height) if height else h
    best, score = None, 0.0

    def gap(px, py, r):
        sx, sy, sw, sh = r
        dx = max(sx - px, 0.0, px - (sx + sw))
        dy = max(sy - py, 0.0, py - (sy + sh))
        return max(dx, dy)
    for py in range(int(y) + 2, int(y + h) - 1, 2):
        for px in range(int(x) + 2, int(x + w) - 1, 2):
            d = min([px - x, x + w - px, py - y, y + h - py] + [gap(px, py, r) for r in slots.values()])
            if d > score:
                best, score = (px, py), d
    if best is None or score < 4:
        raise Failure(f"no point 4 px clear of the controls in header {rect} (best {best}, {score} px): slots {slots}")
    return best


class App:
    def __init__(self, binary, workdir, project=None, settings=None, env=None, args=()):
        self.binary = binary
        # Absolute: tests type paths under it into file panels, which read a relative one as
        # relative to wherever the panel is.
        workdir = os.path.abspath(workdir)
        self.workdir = workdir
        # A Unix socket's path has room for about a hundred bytes: the probe's lives in a short
        # temporary folder of its own, not in the (long) work folder.
        self.sockdir = tempfile.mkdtemp(prefix="zgt")
        self.sock_path = os.path.join(self.sockdir, "p.sock")
        self.settings_dir = os.path.join(workdir, "settings")
        os.makedirs(self.settings_dir, exist_ok=True)
        for name, content in (settings or {}).items():
            with open(os.path.join(self.settings_dir, name), "w", encoding="utf-8") as f:
                f.write(content if isinstance(content, str) else json.dumps(content, indent=2))
        self.log_path = os.path.join(workdir, "app.log")
        full_env = dict(os.environ, ZONUS_SETTINGS_DIR=self.settings_dir, ZONUS_TEST_PROBE=self.sock_path,
                        ZONUS_USER_PRESET_ROOT=os.path.join(workdir, "user-presets"))
        full_env.update(env or {})
        argv = [binary, *([str(project)] if project else []), *args]
        self.proc = subprocess.Popen(argv, stdout=open(self.log_path, "w"), stderr=subprocess.STDOUT, env=full_env)
        self.pid = self.proc.pid
        self._sock = None
        self._file = None
        try:
            self._start()
        except BaseException:
            # A start that failed must not leave the app running: the next test's would share
            # the screen with it.
            self.close()
            raise

    def _start(self):
        started = time.monotonic()
        if not until(lambda: os.path.exists(self.sock_path) or self.proc.poll() is not None, 20):
            raise Failure(f"the app opened no probe in 20 s; log:\n{self.log()}")
        if self.proc.poll() is not None:
            raise Failure(f"the app exited ({self.proc.returncode}); log:\n{self.log()}")
        self._connect()
        if not until(lambda: self.state().get("windows"), 20):
            raise Failure("no window in 20 s")
        self.raise_()
        # AccessKit builds the macOS tree only once a client asks for it: ask, then wait until the
        # menu bar is in it.
        if not until(lambda: any(e["role"] == "AXMenuItem" and e["name"] == "File" for e in self.ax()), 20, 0.3):
            raise Failure("the accessibility tree never showed the menu bar")
        self.startup_seconds = time.monotonic() - started

    # --- the probe -----------------------------------------------------------------------

    def _connect(self):
        self._sock = socket.socket(socket.AF_UNIX)
        self._sock.settimeout(15)
        self._sock.connect(self.sock_path)
        self._file = self._sock.makefile("rw", encoding="utf-8")

    def probe(self, request):
        """One probe request. Not while a platform dialog (a file panel, an alert) is up: the loop
        answers only once the dialog is gone, so the request times out (rs/gui-tests/README.md);
        ask the AX tree instead until it is gone."""
        if self.proc.poll() is not None:
            raise Failure(f"the app is gone (exit {self.proc.returncode}); log tail:\n{self.log()[-3000:]}")
        self._file.write(request + "\n")
        self._file.flush()
        line = self._file.readline()
        if not line:
            raise Failure(f"the probe closed; log tail:\n{self.log()[-3000:]}")
        v = json.loads(line)
        if isinstance(v, dict) and "error" in v and len(v) == 1:
            raise Failure(f"probe {request}: {v['error']}")
        return v

    def state(self):
        return self.probe("state")

    def scene(self):
        return self.probe("scene")

    def graph(self):
        """The box graph. A property whose value is null is left out: undoing the first write of a
        key leaves it null rather than absent, and the app reads a null as the key's default, as
        it does an absent one -- so a test does too."""
        g = self.probe("graph")
        for b in g.get("boxes", []):
            props = b.get("props")
            if props:
                b["props"] = {k: v for k, v in props.items() if v is not None}
        return g

    def boxes(self, type_=None):
        return [b for b in self.graph()["boxes"] if type_ is None or b["type"] == type_]

    def box(self, id_):
        return next((b for b in self.graph()["boxes"] if b["id"] == id_), None)

    def props(self, id_):
        b = self.box(id_)
        if b is None:
            raise Failure(f"no box {id_}")
        return b.get("props", {})

    def transport(self):
        return self.state()["transport"]

    # --- the arrangement and the mixer, from the probe's scene ----------------------------

    def tracks(self):
        """The track rows on screen, top to bottom."""
        return self.scene().get("arrangement", {}).get("tracks", [])

    def track(self, name):
        rows = [t for t in self.tracks() if t["name"] == name]
        if not rows:
            raise Failure(f"no track {name!r} on screen: {[t['name'] for t in self.tracks()]}")
        return rows[0]

    def clips(self):
        return self.scene().get("arrangement", {}).get("clips", [])

    def clip(self, name):
        found = [c for c in self.clips() if c["name"] == name]
        if not found:
            raise Failure(f"no clip {name!r} on screen: {[c['name'] for c in self.clips()]}")
        return found[0]

    def strips(self):
        return self.scene().get("mixer", {}).get("strips", [])

    def strip(self, name):
        found = [s for s in self.strips() if s["name"] == name]
        if not found:
            raise Failure(f"no mixer strip {name!r}: {[s['name'] for s in self.strips()]}")
        return found[0]

    def track_boxes(self):
        """The project's tracks as boxes, in the project's order (the master included)."""
        order = self.state()["tracks"]
        by_id = {b["id"]: b for b in self.boxes("Track")}
        return [by_id[i] for i in order if i in by_id]

    def track_box(self, name):
        found = [b for b in self.boxes("Track") if b.get("props", {}).get("name") == name]
        if not found:
            raise Failure(f"no track box named {name!r}")
        return found[0]

    # --- the accessibility tree ------------------------------------------------------------

    def ax(self):
        return ctl.tree(self.pid)

    def find(self, role, name=None, value=None, nth=0, tree=None):
        """The nth element of role (and name, and value prefix), or None."""
        hits = [e for e in (tree or self.ax()) if e["role"] == role
                and (name is None or e["name"] == name)
                and (value is None or (e["value"] or "").startswith(value))]
        return hits[nth] if len(hits) > nth else None

    def wait_for(self, role, name=None, value=None, timeout=5.0):
        e = until(lambda: self.find(role, name, value), timeout, 0.2)
        if not e:
            raise Failure(f"no {role} {name or ''} {value or ''} within {timeout} s")
        return e

    def gone(self, role, name=None, timeout=5.0):
        if not until(lambda: not self.find(role, name), timeout, 0.2):
            raise Failure(f"{role} {name} still there after {timeout} s")

    def press(self, role, name, nth=0):
        """AXPress on it, as VoiceOver's VO-Space does."""
        ctl.run("press", self.pid, role, name, nth)
        time.sleep(0.1)

    def button(self, name):
        self.press("AXButton", name)

    def readout(self, prefix):
        """The value of the first static text starting with prefix (a toolbar read-out)."""
        e = self.find("AXStaticText", value=prefix)
        if not e:
            raise Failure(f"no read-out starting {prefix!r}")
        return e["value"]

    def menu(self, *path):
        """A menu bar choice: menu("File", "Save"), menu("Track", "Insert", "Folder")."""
        self.press("AXMenuItem", path[0])
        for item in path[1:]:
            e = until(lambda: self.find_menu_item(item), 4.0, 0.15)
            if not e:
                raise Failure(f"no menu item {item!r} under {path}")
            self.click(*centre(e["frame"]))
        time.sleep(0.15)

    def open_menu_elements(self):
        """The elements inside the open menus (AXMenu), never the menu bar's own titles."""
        out, menu_depth = [], None
        for e in self.ax():
            if menu_depth is not None and e["d"] <= menu_depth:
                menu_depth = None
            if e["role"] == "AXMenu":
                menu_depth = e["d"]
            elif menu_depth is not None and e["frame"] and e["frame"][2] > 0:
                out.append(e)
        return out

    def find_menu_item(self, name):
        for e in self.open_menu_elements():
            if e["role"] in ("AXMenuItem", "AXMenuItemCheckBox", "AXMenuItemRadio", "AXCheckBox") and e["name"] == name:
                return e
        return None

    def menu_items(self):
        """The names of the menu items open now."""
        return [e["name"] for e in self.open_menu_elements() if e["role"].startswith("AXMenuItem")]

    def pick(self, which, what=None, timeout=6.0):
        """Clicks an item of the menu open now (a menu bar's, a context menu's or a pop-up
        button's): `which` is its exact name, or a function of the name that accepts it (a label
        with a hint or a count after it). Its name."""
        ok = which if callable(which) else (lambda n: n == which)

        def hit():
            els = [e for e in self.open_menu_elements() if e["role"].startswith("AXMenuItem")]
            if not els:
                # A pop-up button's menu is not always under an AXMenu the walk recognises.
                els = [e for e in self.ax() if e["role"].startswith("AXMenuItem")
                       and e["frame"] and e["frame"][2] > 0]
            return next((e for e in els if ok(e["name"] or "")), None)
        e = until(hit, timeout, 0.15)
        if not e:
            raise Failure(f"no menu item {what or which!r}; open: {self.menu_items()}")
        self.click(*centre(e["frame"]))
        return e["name"]

    def context_menu(self, x, y, *path):
        """A right-click at a point, then the items along path."""
        self.right_click(x, y)
        for item in path:
            e = until(lambda: self.find_menu_item(item), 4.0, 0.15)
            if not e:
                raise Failure(f"no context menu item {item!r}; open: {self.menu_items()}")
            self.click(*centre(e["frame"]))
        time.sleep(0.15)

    def focused_field(self):
        """The text field that has the keyboard focus (an in-place name field), or None."""
        return next((e for e in self.ax() if e["role"] == "AXTextField" and e.get("focused")), None)

    # --- the arrangement's own controls ------------------------------------------------------

    def snap_off(self):
        """Snap to Grid off, so a drag lands where the pointer let go."""
        if self.state()["view"]["snap"]:
            self.button("Snap to Grid")
        self.wait(lambda: not self.state()["view"]["snap"], "snap off")

    def header_point(self, name, height=None):
        """A point on track name's header that is on none of its controls, as far from them as
        the header allows (a right-click there opens the track's menu, a click selects it).
        height limits it to the header's top part: the track's own row, above its bands."""
        t = self.track(name)
        return free_point(t["header"], t.get("slots", {}), height)

    # --- the pointer and the keys ----------------------------------------------------------

    def raise_(self):
        """The app in front, so the keys reach it; a no-op when it already is."""
        if ctl.run("raise", self.pid, check=False).strip() != "active":
            time.sleep(0.3)

    def click(self, x, y):
        ctl.run("click", round(x, 1), round(y, 1))
        time.sleep(0.12)

    def right_click(self, x, y):
        ctl.run("click", round(x, 1), round(y, 1), "right")
        time.sleep(0.15)

    def double_click(self, x, y):
        ctl.run("click", round(x, 1), round(y, 1), "double")
        time.sleep(0.15)

    def modclick(self, x, y, mods):
        ctl.run("modclick", round(x, 1), round(y, 1), mods)
        time.sleep(0.12)

    def move(self, x, y):
        ctl.run("move", round(x, 1), round(y, 1))
        time.sleep(0.08)

    def drag(self, a, b, steps=20, mods=""):
        ctl.run("drag", round(a[0], 1), round(a[1], 1), round(b[0], 1), round(b[1], 1), steps, mods)
        time.sleep(0.15)

    def scroll(self, x, y, lines_y, lines_x=0):
        ctl.run("scroll", round(x, 1), round(y, 1), lines_y, lines_x)
        time.sleep(0.15)

    def click_rect(self, rect, fx=0.5, fy=0.5):
        self.click(*inside(rect, fx, fy))

    def key(self, *combos):
        """Keys by name: key("cmd+s"), key("space"), key("escape")."""
        self.raise_()
        ctl.run("keys", *(ctl.key_args(c) for c in combos))
        time.sleep(0.12)

    def type(self, text):
        self.raise_()
        ctl.run("type", text)
        time.sleep(0.1)

    # --- the platform's dialogs ------------------------------------------------------------

    def choose_path(self, path, confirm=("Open", "Choose", "Import", "Save"), wait_closed=True):
        """The open or save panel up now answered with path, as a person does: Go to Folder
        (⌘⇧G), the path typed, then the default button. A save panel takes the folder that way and
        the file name in its own field. wait_closed=False when the app asks a question right
        after (an alert sheet follows the panel)."""
        if not until(lambda: self.find("AXSheet") or self.find("AXWindow", "Open") or self.find("AXWindow", "Save"), 8, 0.25):
            raise Failure("no file panel came up")
        tree = self.ax()
        save = self.find("AXTextField", "Save As:", tree=tree) is not None or any(
            e["role"] == "AXStaticText" and (e["value"] or "").startswith("Save As") for e in tree)
        target = os.path.dirname(path) if save else path
        self.go_to_folder(target)
        if save:
            # The panel hides the extension and adds its own: a person types the bare name.
            self.key("cmd+a")
            self.type(os.path.splitext(os.path.basename(path))[0])
            time.sleep(0.2)
        tree = self.ax()
        for name in confirm:
            if self.find("AXButton", name, tree=tree):
                self.press("AXButton", name)
                break
        else:
            self.key("return")
        if wait_closed and not until(lambda: not self.find("AXSheet"), 8, 0.25):
            raise Failure("the file panel stayed up")
        time.sleep(0.3)

    def go_to_folder(self, target):
        """Go to Folder in the panel up now: ⌘⇧G, the path typed, Return until its field is gone.
        The field takes a moment to list its completions, and a Return before that is lost."""
        self.key("cmd+shift+g")
        typed = lambda: next((e for e in self.ax() if e["role"] in ("AXTextField", "AXComboBox")
                              and (e["value"] or "").rstrip("/") == target.rstrip("/")), None)
        if not until(lambda: any(e["role"] in ("AXTextField", "AXComboBox") and e["focused"] for e in self.ax()), 4, 0.2):
            raise Failure("Go to Folder opened no field")
        self.type(target)
        if not until(typed, 4, 0.2):
            raise Failure(f"Go to Folder's field never held {target}")
        for _ in range(4):
            time.sleep(0.4)
            self.key("return")
            if until(lambda: not typed(), 3, 0.25):
                time.sleep(0.4)
                return
        raise Failure(f"Go to Folder kept {target} after four Returns")

    def answer_alert(self, button, timeout=6.0):
        """Presses button on the alert up now (a sheet or a window of its own)."""
        e = until(lambda: self.find("AXButton", button), timeout, 0.25)
        if not e:
            raise Failure(f"no alert button {button!r}")
        self.press("AXButton", button)
        time.sleep(0.3)

    # --- checks ----------------------------------------------------------------------------

    def wait(self, test, what, timeout=5.0):
        """Waits for test() to be truthy; a Failure naming what, with its last value, if not."""
        last = [None]

        def t():
            last[0] = test()
            return last[0]
        if not until(t, timeout, 0.1):
            raise Failure(f"{what} (after {timeout} s; last {last[0]!r})")
        return last[0]

    # --- the end ---------------------------------------------------------------------------

    def log(self):
        try:
            with open(self.log_path, encoding="utf-8", errors="replace") as f:
                return f.read()
        except OSError:
            return ""

    def screenshot(self, path):
        ctl.run("shot", self.pid, path, check=False)

    def alive(self):
        return self.proc.poll() is None

    def close(self):
        try:
            if self._sock:
                self._sock.close()
        except OSError:
            pass
        if self.proc.poll() is None:
            self.proc.send_signal(signal.SIGTERM)
            try:
                self.proc.wait(5)
            except subprocess.TimeoutExpired:
                self.proc.kill()
                self.proc.wait(5)
        shutil.rmtree(self.sockdir, ignore_errors=True)
