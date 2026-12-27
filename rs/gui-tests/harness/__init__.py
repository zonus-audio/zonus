"""The GUI tests' harness: the real app (`App`), the tests' registry (`test`) and fixtures."""

from .app import App, Failure, centre, free_point, inside, until
from .fixtures import Skip, corpus_copy, dock_layout, midi_file, read_project_json, saved_boxes, sine_wav
from .runner import test
from .tempo import beat_at_seconds, seconds_at_beat, span_px, tempo_points

__all__ = [
    "App", "Failure", "Skip", "centre", "corpus_copy", "dock_layout", "free_point", "inside",
    "midi_file", "read_project_json", "saved_boxes", "seconds_at_beat", "beat_at_seconds", "sine_wav",
    "span_px", "tempo_points", "test", "until",
]
