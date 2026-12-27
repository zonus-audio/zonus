#!/usr/bin/env python3
"""Standard MIDI Files for the MIDI file oracle, each built byte by byte to reach a corner of
reading one. Written to <corpus>/midi/<name>.mid.

    make-midi-files.py <corpus root>

`oracle midi-song <file> <corpus>/midi/<name>.json` records what is read; look at it before keeping it."""
import pathlib
import struct
import sys


def vlq(v):
    out = [v & 0x7F]
    v >>= 7
    while v:
        out.insert(0, (v & 0x7F) | 0x80)
        v >>= 7
    return bytes(out)


def meta(kind, data):
    return bytes([0xFF, kind]) + vlq(len(data)) + data


def track(events, end=True):
    body = b"".join(vlq(d) + e for d, e in events)
    if end:
        body += vlq(0) + meta(0x2F, b"")
    return b"MTrk" + struct.pack(">I", len(body)) + body


def header(fmt, ntracks, division, length=6):
    return b"MThd" + struct.pack(">IHHh", length, fmt, ntracks, division)


def song(fmt, division, tracks, **kw):
    return header(fmt, len(tracks), division, **kw) + b"".join(tracks)


def riff(data):
    body = b"RMIDdata" + struct.pack("<I", len(data)) + data + b"\0" * (len(data) % 2)
    return b"RIFF" + struct.pack("<I", len(body)) + body


conductor = track([
    (0, meta(0x03, "Conductor".encode())),
    (0, meta(0x51, bytes([0x07, 0xA1, 0x20]))),          # 120 BPM
    (0, meta(0x58, bytes([7, 3, 24, 8]))),                # 7/8
    (960, meta(0x06, "Verse".encode())),
    (0, meta(0x07, "Cue point".encode())),
    (500, meta(0x58, bytes([3, 2, 24, 8]))),               # 3/4 off a bar line
    (100, meta(0x51, bytes([0x06, 0x1A, 0x80]))),          # 150 BPM
    (0, meta(0x59, bytes([0xFE, 0]))),                     # key signature
    (0, meta(0x54, bytes([0, 0, 0, 0, 0]))),               # SMPTE offset
    (0, meta(0x7F, bytes([0, 0, 0x41]))),                  # sequencer-specific
    (0, meta(0x01, "text".encode())),
    (0, meta(0x05, "la".encode())),
    (0, meta(0x21, bytes([0]))),                           # MIDI port: other meta
])

notes = track([
    (0, meta(0x03, "Keys — ünicode".encode())),
    (0, bytes([0x90, 60, 100])),
    (0, bytes([64, 90])),                                  # running status
    (120, bytes([0x80, 60, 0])),
    (0, bytes([0x90, 60, 80])),                            # re-struck at its own off's tick
    (240, bytes([0x90, 60, 70])),                          # re-strike: ends the note before
    (0, bytes([0x90, 67, 0])),                             # an off by velocity 0 with no on
    (60, bytes([0x80, 64, 0])),
    (0, bytes([0xB0, 1, 64])),
    (0, bytes([0xB0, 123, 0])),                            # channel mode
    (10, bytes([0xE0, 0x00, 0x50])),
    (10, bytes([0xC0, 5])),
    (0, bytes([0xD1, 33])),
    (0, bytes([0xA2, 60, 20])),
    (0, bytes([0xF0, 3, 0x7E, 0x09, 0xF7])),               # sysex with its length
    (5, bytes([0x91, 72, 127])),
    (0, bytes([0x81, 72, 0])),                             # on and off at one tick
    (50, bytes([0x92, 48, 1])),                            # never ended: to the track's end
    (400, bytes([0xB2, 7, 100])),
])

drums = track([
    (0, meta(0x03, "Drums".encode())),
    (0, bytes([0x99, 36, 110])),
    (10, bytes([0x89, 36, 64])),
    (230, bytes([0x99, 38, 90])),
    (0, bytes([0x99, 38, 95])),                            # two ons of one key at one tick
    (240, bytes([0x89, 38, 0])),
], end=False)                                              # no end-of-track: the writer adds one

empty = track([(0, meta(0x03, "Lyrics only".encode())), (0, meta(0x05, "oh".encode()))])

files = {
    "parts-480": song(1, 480, [conductor, notes, drums, empty]),
    "type0-96": song(0, 96, [track([(0, bytes([0x90, 40, 64])), (96, bytes([0x80, 40, 64])),
                                     (0, bytes([0x90, 41, 64])), (33, bytes([0x80, 41, 0]))])]),
    "type2-960": song(2, 960, [notes, drums]),
    "riff": riff(song(1, 480, [notes])),
    "smpte": song(1, -(25 << 8) | 40, [notes]),
    "long-header": header(1, 1, 480, length=8) + b"\0\0" + notes,
    "trailing-bytes": song(1, 480, [notes]) + b"\0",
    "truncated": song(1, 480, [notes])[:-5],
    "not-midi": b"RIFF....WAVEfmt ",
    "unknown-chunk": header(1, 2, 480) + b"XTRA" + struct.pack(">I", 3) + b"abc" + notes,
}

out = pathlib.Path(sys.argv[1]) / "midi"
out.mkdir(parents=True, exist_ok=True)
for name, data in files.items():
    (out / f"{name}.mid").write_bytes(data)
print(f"wrote {len(files)} files to {out}")
