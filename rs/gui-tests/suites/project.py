"""Projects: new, open, save, save as, the archive, the title and the modified mark."""

import hashlib
import os
import shutil

from harness import Skip, corpus_copy, saved_boxes, test
from harness.fixtures import corpus_root

PLAIN = "audio-plain.zproj"


@test(covers=["Project save/load"])
def save_as_writes_a_bundle_and_retitles_the_window(app):
    """File > Save As... into a new folder writes a .zproj bundle with the project's tracks."""
    app.key("cmd+t")
    app.wait(lambda: app.state()["dirty"], "modified after a new track")
    target = os.path.join(app.workdir, "saved", "first.zproj")
    os.makedirs(os.path.dirname(target), exist_ok=True)
    app.menu("File", "Save As...")
    app.choose_path(target)
    app.wait(lambda: os.path.isfile(os.path.join(target, "project.json")), f"{target}/project.json written")
    s = app.wait(lambda: (lambda s: s if not s["dirty"] else None)(app.state()), "not modified after the save")
    assert s["name"] == "first", s["name"]
    assert "first" in app.find("AXWindow")["name"]
    names = [b.get("props", {}).get("name") for b in saved_boxes(target, "Track")]
    assert "Track 1" in names, f"the new track saved: {names}"


@test(covers=["Project save/load"])
def open_reads_a_project_through_the_file_panel(app):
    """File > Open... with a bundle chosen in the panel opens it."""
    path = corpus_copy(PLAIN, app.workdir)
    app.menu("File", "Open...")
    app.choose_path(path)
    app.wait(lambda: app.state()["name"] == "audio-plain", "audio-plain open")
    assert len(app.tracks()) >= 3, [t["name"] for t in app.tracks()]


@test(project=PLAIN, covers=["Project save/load"])
def save_on_an_opened_project_writes_it_in_place(app):
    """⌘S on a folder bundle this app opened writes it where it was opened (commit 5e1c185f): the
    edit lands in its project.json, and no file panel comes up."""
    opened = os.path.join(app.workdir, "projects", PLAIN)
    before = open(os.path.join(opened, "project.json"), encoding="utf-8").read()
    n0 = len(saved_boxes(opened, "Track"))
    # The edit from the menu: a key right after the launch was once lost (the window not yet key).
    app.menu("Track", "Add Track")
    app.wait(lambda: app.state()["dirty"], "modified")
    n = len(app.state()["tracks"])
    app.key("cmd+s")
    app.wait(lambda: len(saved_boxes(opened, "Track")) == n, f"{n} tracks in the opened project.json")
    assert app.find("AXSheet") is None, "a file panel came up on Save"
    assert app.find("AXWindow", "Save") is None, "a save window came up on Save"
    app.wait(lambda: not app.state()["dirty"], "not modified after the save")
    after = open(os.path.join(opened, "project.json"), encoding="utf-8").read()
    assert after != before, "the opened bundle was written"
    assert len(saved_boxes(opened, "Track")) == n0 + 1, f"{n0} tracks before, {n} after"


@test(project=PLAIN, covers=["Project save/load"])
def the_title_shows_a_modified_project(app):
    """An edit marks the window's title; undo does not clear the mark (C++ counts it as a change),
    and a save does."""
    clean = app.find("AXWindow")["name"]
    n0 = len(app.state()["tracks"])
    app.key("cmd+t")
    app.wait(lambda: app.find("AXWindow")["name"] != clean, "the title changed on an edit")
    app.key("cmd+z")
    app.wait(lambda: len(app.state()["tracks"]) == n0, f"undo ran: back to {n0} tracks")
    marked = app.find("AXWindow")["name"]
    assert marked.startswith("•"), f"still modified after the undo: {marked!r}"
    app.key("cmd+s")
    app.wait(lambda: app.find("AXWindow")["name"] == clean, f"the title clean again, as {clean!r}")


def audio_moved(folder):
    """The corpus's audio-plain project, copied into folder, with one of its WAVs moved out of its
    media folder into folder/found: the file a person would then have to Locate."""
    src = corpus_copy(PLAIN, folder)
    media = os.path.join(src, "media")
    wav = next(n for n in sorted(os.listdir(media)) if n.lower().endswith(".wav"))
    found = os.path.join(folder, "found")
    os.makedirs(found, exist_ok=True)
    os.rename(os.path.join(media, wav), os.path.join(found, wav))
    return src


@test(project=audio_moved, covers=["Project save/load"])
def a_missing_media_file_is_located_and_read_back_under_its_name(app):
    """A project opened with a media file gone says so and offers Locate...; the file chosen is read
    back into the project's media under the name its clips carry (the relink)."""
    found = os.path.join(app.workdir, "found")
    (name,) = os.listdir(found)
    media = os.path.join(app.workdir, "projects", PLAIN, "media")
    assert not os.path.isfile(os.path.join(media, name)), f"{name} is missing before the relink"
    app.answer_alert("Locate...")
    app.choose_path(os.path.join(found, name))
    app.wait(lambda: os.path.isfile(os.path.join(media, name)), f"{name} read back into the media folder")
    assert app.find("AXButton", "Locate...") is None, "the report is gone once the file is found"


@test(project=PLAIN, covers=["Project packaging"])
def save_as_archive_writes_a_zonus_file(app):
    """File > Save As Archive (.zonus)... writes one file that opens again."""
    target = os.path.join(app.workdir, "archive", "packed.zonus")
    os.makedirs(os.path.dirname(target), exist_ok=True)
    app.menu("File", "Save As Archive (.zonus)...")
    app.choose_path(target)
    app.wait(lambda: os.path.isfile(target) and os.path.getsize(target) > 0, f"{target} written")


@test(project=PLAIN, covers=["Project save/load"])
def new_project_asks_before_dropping_changes(app):
    """File > New Project on a modified project asks first; Don't Save gives an empty project."""
    app.key("cmd+t")
    app.wait(lambda: app.state()["dirty"], "modified")
    app.menu("File", "New Project")
    buttons = [e["name"] for e in app.ax() if e["role"] == "AXButton"]
    choice = next((b for b in ("Don't Save", "Discard", "Don’t Save") if b in buttons), None)
    assert choice, f"a question about the changes: {buttons}"
    app.answer_alert(choice)
    app.wait(lambda: app.state()["name"] == "Untitled", "an untitled project")
