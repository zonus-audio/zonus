"""What a test starts from: copies of the oracle corpus's projects, and generated audio and MIDI.

Nothing a test does may reach the corpus or the user's files: every project is copied into the
test's own folder first.
"""

import math
import os
import pathlib
import shutil
import struct
import wave

CORPUS = "zonus-oracle-corpus-4/2026-10-19"


class Skip(Exception):
    """A test that cannot run here (no corpus, no plug-in), with the reason."""


def corpus_root():
    """`ZONUS_ORACLE_CORPUS`, else the corpus beside the repository or beside a folder that holds it."""
    beside = [os.path.join(folder, CORPUS) for folder in map(str, pathlib.Path(__file__).resolve().parents)]
    return os.environ.get("ZONUS_ORACLE_CORPUS") or next(filter(os.path.isdir, beside), beside[-1])


def corpus_copy(name, workdir):
    """A copy of corpus project name (`audio-plain.zproj`) in workdir; Skip without the corpus."""
    src = os.path.join(corpus_root(), name)
    if not os.path.isdir(src):
        raise Skip(f"no oracle corpus project {src} (set ZONUS_ORACLE_CORPUS)")
    dst = os.path.join(workdir, "projects", name)
    shutil.rmtree(dst, ignore_errors=True)
    shutil.copytree(src, dst)
    return dst


def sine_wav(path, seconds=2.0, hz=440.0, rate=48000, channels=2, level=0.5):
    """A 16-bit sine, written with the standard library only."""
    os.makedirs(os.path.dirname(path), exist_ok=True)
    n = int(seconds * rate)
    frames = bytearray()
    for i in range(n):
        s = int(level * 32767 * math.sin(2 * math.pi * hz * i / rate))
        frames += struct.pack("<h", s) * channels
    with wave.open(path, "wb") as w:
        w.setnchannels(channels)
        w.setsampwidth(2)
        w.setframerate(rate)
        w.writeframes(bytes(frames))
    return path


def midi_file(path, notes=((60, 0, 480), (64, 480, 480), (67, 960, 480)), ppq=480):
    """A type-0 standard MIDI file of (note, start tick, length tick)."""
    os.makedirs(os.path.dirname(path), exist_ok=True)
    events = []
    for note, start, length in notes:
        events.append((start, bytes([0x90, note, 100])))
        events.append((start + length, bytes([0x80, note, 0])))
    events.sort(key=lambda e: e[0])

    def vlq(v):
        out = [v & 0x7F]
        v >>= 7
        while v:
            out.insert(0, (v & 0x7F) | 0x80)
            v >>= 7
        return bytes(out)
    track = bytearray()
    now = 0
    for t, data in events:
        track += vlq(t - now) + data
        now = t
    track += b"\x00\xff\x2f\x00"
    with open(path, "wb") as f:
        f.write(b"MThd" + struct.pack(">IHHH", 6, 0, 1, ppq))
        f.write(b"MTrk" + struct.pack(">I", len(track)) + bytes(track))
    return path


def read_project_json(bundle):
    """A saved bundle's project.json, parsed: {format, formatVersion, sampleRate, graph}."""
    import json
    with open(os.path.join(bundle, "project.json"), encoding="utf-8") as f:
        return json.load(f)


def saved_boxes(bundle, type_=None):
    """The boxes of a saved bundle's graph, of type_ when given."""
    boxes = read_project_json(bundle).get("graph", {}).get("boxes", [])
    return [b for b in boxes if type_ is None or b.get("type") == type_]


def dock_layout(mixer=0.55, routing=0.4):
    """Settings files (`ui.json`) with the default panels, the mixer taking `mixer` of the
    window's height and the Routing panel `routing` of the right-hand column. The default layout
    gives the mixer a third of the window: too short for its insert positions and for a fader
    worth dragging."""
    def tabs(*panels):
        return {"kind": "tabs", "panels": list(panels), "active": 0}

    def split(o, children, ratios):
        return {"kind": "split", "orientation": o, "children": children, "ratios": ratios}

    right = split("v", [tabs("fx"), tabs("routing")], [1 - routing, routing])
    top = split("h", [tabs("arrangement"), right], [0.78, 0.22])
    root = split("v", [tabs("toolbar:transport"), tabs("toolbar:main"), top, tabs("mixer")],
                 [0.05, 0.04, 0.91 - mixer, mixer])
    return {"ui.json": {"dockLayout": {
        "windows": [{"id": "main", "isMain": True, "x": 0, "y": 0, "w": 1280, "h": 860,
                     "alwaysOnTop": False, "root": root}],
        "closedPanels": ["tempoTable", "sendMatrix", "inspector", "browser"],
    }}}
