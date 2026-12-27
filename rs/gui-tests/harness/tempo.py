"""The project's tempo map, as zonus-model's `tempo_map` reads the root's `tempoPoints`: between
two points the tempo ramps linearly in beats when the LATER point's `ramp` is set (a ramp into
it), and otherwise holds the earlier point's tempo and jumps at the later one. The arrangement
draws time in beats (`pixels_per_beat`), so a test that converts seconds to pixels in a project
with more than one tempo goes through here."""

import math


def _segment(b0, t0, b1, t1, beat, ramp):
    """Seconds from b0 to beat inside the segment (b0, t0) -> (b1, t1) (`time_from_to`)."""
    if not ramp or b1 <= b0 or abs(t1 - t0) < 1e-9:
        return (beat - b0) * 60.0 / t0
    k = (t1 - t0) / (b1 - b0)
    return 60.0 / k * math.log((t0 + k * (beat - b0)) / t0)


def seconds_at_beat(points, beat):
    """The time of beat (from the start) under points (the root's `tempoPoints`)."""
    t = 0.0
    for i, p in enumerate(points):
        nxt = points[i + 1] if i + 1 < len(points) else None
        end = nxt["beat"] if nxt else math.inf
        if beat <= end or nxt is None:
            if nxt is None:
                return t + (beat - p["beat"]) * 60.0 / p["bpm"]
            return t + _segment(p["beat"], p["bpm"], end, nxt["bpm"], beat, nxt.get("ramp", False))
        t += _segment(p["beat"], p["bpm"], end, nxt["bpm"], end, nxt.get("ramp", False))
    return t


def beat_at_seconds(points, seconds):
    """The beat at a time: seconds_at_beat inverted (it only grows)."""
    lo, hi = 0.0, 1.0
    while seconds_at_beat(points, hi) < seconds:
        hi *= 2
    for _ in range(80):
        mid = (lo + hi) / 2
        if seconds_at_beat(points, mid) < seconds:
            lo = mid
        else:
            hi = mid
    return (lo + hi) / 2


def tempo_points(app):
    """The project's tempo points, off the root box."""
    root = next(b for b in app.boxes("Root"))
    return root["props"].get("tempoPoints") or [{"beat": 0.0, "bpm": root["props"].get("tempo", 120.0)}]


def span_px(app, start, length):
    """How wide the arrangement draws [start, start + length) seconds, at its zoom now."""
    pts = tempo_points(app)
    ppb = app.state()["view"]["pixels_per_beat"]
    return (beat_at_seconds(pts, start + length) - beat_at_seconds(pts, start)) * ppb
