"""Finding, choosing and running the tests, and what a run leaves behind.

A test is a function in suites/<suite>.py decorated with @test: it gets a fresh app (`App`) and
fails by raising (a plain `assert` or `Failure`). A failed test leaves, in its folder under the
run's output: a screenshot of the app's window, the probe's state, scene and graph, the AX tree and
the app's log.
"""

import importlib
import json
import os
import re
import sys
import time
import traceback

from . import ctl
from .app import App, Failure
from .fixtures import Skip, corpus_copy

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
SUITES = os.path.join(ROOT, "suites")
REGISTRY = []


class Test:
    def __init__(self, fn, suite, project, settings, env, covers, slow):
        self.fn = fn
        self.suite = suite
        self.name = fn.__name__
        self.project = project
        self.settings = settings
        self.env = env
        self.covers = covers
        self.slow = slow
        self.doc = (fn.__doc__ or "").strip().splitlines()[0] if fn.__doc__ else ""

    @property
    def id(self):
        return f"{self.suite}.{self.name}"


def test(project=None, settings=None, env=None, covers=(), slow=False):
    """Registers a GUI test.

    project  a corpus project's name ("audio-plain.zproj"), copied and opened at launch; or a
             function of the test's folder returning the path to open
    settings files for the test's own settings folder: {"settings.json": {...}}
    env      more environment for the app
    covers   the rows of docs/rust-parity.md the test exercises (the coverage report reads them)
    slow     left out of a run unless --slow
    """
    def wrap(fn):
        suite = fn.__module__.rsplit(".", 1)[-1]
        REGISTRY.append(Test(fn, suite, project, settings, env, tuple(covers), slow))
        return fn
    return wrap


def discover():
    sys.path.insert(0, ROOT)
    for f in sorted(os.listdir(SUITES)):
        if f.endswith(".py") and not f.startswith("_"):
            importlib.import_module(f"suites.{f[:-3]}")
    return list(REGISTRY)


def select(tests, selectors, keyword, slow):
    """What the selectors name: a suite ("mixer"), a test ("mixer.mute_from_strip"), or a glob
    ("mixer.*fader*"); everything when none. -k keeps the ids containing keyword."""
    chosen = []
    for t in tests:
        if selectors:
            ok = any(s == t.suite or s == t.id or re.fullmatch(s.replace(".", r"\.").replace("*", ".*"), t.id)
                     for s in selectors)
        else:
            ok = True
        if keyword and keyword.lower() not in t.id.lower():
            ok = False
        if t.slow and not slow and not any(s == t.id for s in selectors):
            ok = False
        if ok:
            chosen.append(t)
    return chosen


def dump_failure(app, folder):
    """What a person needs to see why it failed, in the test's folder. The AX tree first: while a
    platform dialog is up the probe is not asked (it would only time out, README)."""
    try:
        app.screenshot(os.path.join(folder, "window.png"))
    except Exception:  # noqa: BLE001 -- the dump must not hide the failure
        pass
    tree = []
    try:
        tree = app.ax()
        with open(os.path.join(folder, "ax-tree.jsonl"), "w", encoding="utf-8") as f:
            for e in tree:
                f.write(json.dumps(e, ensure_ascii=False) + "\n")
    except Exception:  # noqa: BLE001
        pass
    if any(e["role"] == "AXSheet" or e.get("sub") in ("AXDialog", "AXSystemDialog") for e in tree):
        with open(os.path.join(folder, "state.json"), "w", encoding="utf-8") as f:
            f.write('{"skipped": "a platform dialog was up: the probe was not asked"}\n')
        return
    for what in ("state", "scene", "graph"):
        try:
            with open(os.path.join(folder, f"{what}.json"), "w", encoding="utf-8") as f:
                json.dump(app.probe(what), f, indent=1, ensure_ascii=False)
        except Exception:  # noqa: BLE001
            pass


def run_one(t, binary, out):
    folder = os.path.join(out, t.suite, t.name)
    os.makedirs(folder, exist_ok=True)
    app = None
    started = time.monotonic()
    try:
        project = None
        if isinstance(t.project, str):
            project = corpus_copy(t.project, folder)
        elif callable(t.project):
            project = t.project(folder)
        app = App(binary, folder, project=project, settings=t.settings, env=t.env)
        t.fn(app)
        return "PASS", "", time.monotonic() - started
    except Skip as e:
        return "SKIP", str(e), time.monotonic() - started
    except (Failure, AssertionError) as e:
        if app:
            dump_failure(app, folder)
        detail = str(e) or traceback.format_exc(limit=3)
        return "FAIL", f"{detail}\n{trace_line(e)}", time.monotonic() - started
    except Exception as e:  # noqa: BLE001 -- a broken test is reported, the run goes on
        if app:
            dump_failure(app, folder)
        return "ERROR", f"{type(e).__name__}: {e}\n{traceback.format_exc(limit=4)}", time.monotonic() - started
    finally:
        if app:
            app.close()
            with open(os.path.join(folder, "app.log"), "w", encoding="utf-8") as f:
                f.write(app.log())


def trace_line(e):
    """The test's own line that raised."""
    for frame in reversed(traceback.extract_tb(e.__traceback__)):
        if os.sep + "suites" + os.sep in frame.filename:
            return f"  at {os.path.basename(frame.filename)}:{frame.lineno}: {frame.line}"
    return ""


def screen_locked():
    """True when the window server says the session's screen is locked. Its absence proves
    nothing (a bench once saw no flag on a locked screen), so this only refuses a run, never
    vouches for one."""
    import subprocess
    out = subprocess.run(["ioreg", "-n", "Root", "-d1", "-a"], capture_output=True, text=True).stdout
    i = out.find("<key>CGSSessionScreenIsLocked</key>")
    return i >= 0 and out[i:i + 80].find("<true/>") >= 0


def preflight(binary):
    problems = []
    if not os.path.exists(binary):
        problems.append(f"no app at {binary}: build it with rs/scripts/build.sh, or pass --app")
    if sys.platform == "darwin" and screen_locked():
        problems.append("the screen is locked: a locked Mac draws no windows (white, and no "
                        "accessibility tree); unlock it")
    if sys.platform != "darwin":
        problems.append("the GUI tests drive macOS's accessibility API; this is " + sys.platform)
    else:
        ctl.build()
        if not ctl.trusted():
            problems.append("this terminal may not use the Accessibility API: allow it in System Settings > "
                            "Privacy & Security > Accessibility (and Screen Recording for the failure screenshots)")
    return problems
