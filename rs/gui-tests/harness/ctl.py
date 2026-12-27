"""zonusctl, the AX and input helper (zonusctl.swift), called from Python.

Every call is a process of its own: the AX API answers per request, and each request waits for the
app's run loop (about 30 ms an element while the app ticks), so a whole tree takes seconds. Read the
probe for state; read the tree only for what only the tree holds (a menu item, a dialog's button).
"""

import json
import os
import subprocess

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
RS = os.path.dirname(ROOT)
CTL = os.path.join(RS, "target", "gui-tests", "zonusctl")
SOURCE = os.path.join(ROOT, "zonusctl.swift")


class CtlError(RuntimeError):
    pass


def build():
    """zonusctl, compiled when missing or older than its source."""
    if os.path.exists(CTL) and os.path.getmtime(CTL) >= os.path.getmtime(SOURCE):
        return
    os.makedirs(os.path.dirname(CTL), exist_ok=True)
    subprocess.run(["swiftc", "-O", "-o", CTL, SOURCE], check=True)


def run(*args, check=True):
    r = subprocess.run([CTL, *map(str, args)], capture_output=True, text=True)
    if check and r.returncode != 0:
        raise CtlError(f"zonusctl {' '.join(map(str, args))}: {r.stderr.strip()}")
    return r.stdout


def trusted():
    return run("trusted", check=False).strip() == "trusted"


def tree(pid):
    """Every element of the app's windows, in order: dicts of d (depth), role, sub, name, value,
    frame [x, y, w, h], enabled, focused."""
    out = []
    for line in run("tree", pid).splitlines():
        try:
            out.append(json.loads(line))
        except json.JSONDecodeError:
            pass
    return out


# The US ANSI virtual key codes, by what the key is called. Letters are layout-independent enough
# (the user's Slovak QWERTY puts them where US does); digits and punctuation are NOT: on a non-US
# layout the same code types something else, so a test names a command through its menu instead.
KEYCODES = {
    "a": 0, "s": 1, "d": 2, "f": 3, "h": 4, "g": 5, "z": 6, "x": 7, "c": 8, "v": 9, "b": 11,
    "q": 12, "w": 13, "e": 14, "r": 15, "y": 16, "t": 17, "1": 18, "2": 19, "3": 20, "4": 21,
    "6": 22, "5": 23, "=": 24, "9": 25, "7": 26, "-": 27, "8": 28, "0": 29, "]": 30, "o": 31,
    "u": 32, "[": 33, "i": 34, "p": 35, "return": 36, "enter": 36, "l": 37, "j": 38, "'": 39,
    "k": 40, ";": 41, "\\": 42, ",": 43, "/": 44, "n": 45, "m": 46, ".": 47, "tab": 48,
    "space": 49, "`": 50, "backspace": 51, "delete": 51, "escape": 53, "esc": 53,
    "forwarddelete": 117, "home": 115, "end": 119, "pageup": 116, "pagedown": 121,
    "left": 123, "right": 124, "down": 125, "up": 126,
    "f1": 122, "f2": 120, "f3": 99, "f4": 118, "f5": 96, "f6": 97, "f7": 98, "f8": 100,
}
MODS = {"cmd", "shift", "alt", "ctrl"}


def key_args(combo):
    """"cmd+shift+s" as zonusctl's "1:cmd,shift"."""
    parts = [p.strip().lower() for p in combo.split("+")]
    mods = [p for p in parts if p in MODS]
    keys = [p for p in parts if p not in MODS]
    if len(keys) != 1 or keys[0] not in KEYCODES:
        raise ValueError(f"not a key combination zonusctl knows: {combo!r}")
    code = KEYCODES[keys[0]]
    return f"{code}:{','.join(mods)}" if mods else str(code)
