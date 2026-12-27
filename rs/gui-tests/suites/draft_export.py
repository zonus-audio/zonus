"""Draft while working, final on export (note: that two exports are identical would pass without
the live upgrade too, the offline build being always final; the unit tests prove the upgrade): Project Settings > Stretch quality chosen as a person
chooses it, then File > Export Audio... through its dialog and the save panel. An export made with
the draft setting on must be the very render the same project gives with final quality always."""

import math
import os
import wave

from harness import test
from suites.settings import PROJECT, choose, close_window, count_windows, click_in, open_window, root_props
from suites.timeline import PLAIN, at_beat, markers, shown_markers, unscrolled

STRETCHED = "stretch-warp.zproj"  # a clip stretched 1.25 and transposed, one following the tempo
DRAFT = "Draft while working, final on export"
FINAL = "Final quality always"
DIALOG = "Export Audio"


def set_stretch_quality(app, item, drafting):
    """Project Settings > Stretch quality chosen, the project's setting read back from the graph."""
    open_window(app, PROJECT, "File", "Project Settings...")
    choose(app, PROJECT, "Stretch quality", item)
    app.wait(lambda: bool(root_props(app).get("draftStretchWhileEditing", False)) == drafting,
             f"the project's draftStretchWhileEditing is {drafting}")
    close_window(app, PROJECT)


def export_audio(app, name):
    """File > Export Audio..., Export... in its dialog, the file named in the save panel, and the
    "Export finished" alert answered; the WAV it wrote."""
    app.menu("File", "Export Audio...")
    app.wait(lambda: count_windows(app, DIALOG) == 1, "the Export Audio dialog opened")
    click_in(app, DIALOG, "AXButton", "Export...")
    path = os.path.join(app.workdir, "exports", f"{name}.wav")
    os.makedirs(os.path.dirname(path), exist_ok=True)
    app.choose_path(path, wait_closed=False)
    app.answer_alert("OK", timeout=90)
    app.wait(lambda: os.path.isfile(path), f"{name}.wav written", timeout=10)
    return path


def samples(path):
    """(channels, frames, the samples as signed integers) of a PCM WAV."""
    with wave.open(path, "rb") as w:
        width, channels, frames = w.getsampwidth(), w.getnchannels(), w.getnframes()
        raw = w.readframes(frames)
    step = width
    values = [int.from_bytes(raw[i:i + step], "little", signed=True) for i in range(0, len(raw), step)]
    return channels, frames, width, values


@test(project=PLAIN, covers=["AI-8 Render a range, per track, stems"])
def export_audio_writes_a_wav_per_top_level_track_for_a_region(app):
    """Draw a region in the arrangement and export it as stems through the File menu."""
    unscrolled(app)
    lane = shown_markers(app)
    y = lane[1] + lane[3] / 2
    app.drag((at_beat(app, lane, 2), y), (at_beat(app, lane, 6), y))
    region = app.wait(lambda: markers(app), "the export region exists")[0]
    assert abs(region["lengthSec"] - 2.0) < 1e-6

    open_window(app, DIALOG, "File", "Export Audio...")
    click_in(app, DIALOG, "AXRadioButton", "Region")
    choose(app, DIALOG, "Output", "Stems")
    choose(app, DIALOG, "Bit depth", "16-bit")
    folder = os.path.join(app.workdir, "region-stems")
    os.makedirs(folder)
    click_in(app, DIALOG, "AXButton", "Export...")
    app.choose_path(folder, wait_closed=False)
    app.answer_alert("OK", timeout=90)
    files = sorted(name for name in os.listdir(folder) if name.endswith(".wav"))
    assert len(files) == len(app.track_boxes()) - 1, files
    for name in files:
        with wave.open(os.path.join(folder, name), "rb") as wav:
            assert wav.getnframes() == 4 * wav.getframerate(), name  # two-second region and tail


@test(project=STRETCHED, covers=["Draft while working, final on export"])
def an_export_with_draft_on_is_the_render_final_quality_always_gives(app):
    """Stretch quality set to "Draft while working, final on export", File > Export Audio... writes
    a WAV; the setting changed back to "Final quality always", a second export of the same project
    writes the same samples: the export never shipped the draft. The setting stays on after the
    first export (it is not a mode change)."""
    set_stretch_quality(app, DRAFT, True)
    drafted = export_audio(app, "draft-on")
    assert root_props(app).get("draftStretchWhileEditing") is True, "the export left the setting on"
    set_stretch_quality(app, FINAL, False)
    final = export_audio(app, "final-always")
    (c1, f1, w1, a), (c2, f2, w2, b) = samples(drafted), samples(final)
    assert (c1, f1, w1) == (c2, f2, w2), f"the same shape: {(c1, f1, w1)} against {(c2, f2, w2)}"
    assert f1 > 0 and any(a), f"something was rendered: {f1} frames"
    top = float(1 << (8 * w1 - 1))
    worst = max(abs(x - y) for x, y in zip(a, b))
    differing = sum(1 for x, y in zip(a, b) if x != y)
    print(f"  draft-on export against final-always export: {f1} frames x {c1} ch, {differing} samples differ, "
          f"worst {worst} of {top:.0f} ({20 * math.log10(max(worst, 1e-9) / top):.1f} dBFS)")
    assert worst == 0, f"the draft setting changed the export: {differing} samples differ, worst {worst}"
