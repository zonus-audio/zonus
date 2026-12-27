# Crash recovery — design

> **Implementation (Rust):** `zonus-model` [`recovery.rs`](../rs/crates/zonus-model/src/recovery.rs) (the states on disk); `zonus-app-core` [`recovery.rs`](../rs/crates/zonus-app-core/src/recovery.rs) (when one is written, the writer thread, the menu's rows), [`session.rs`](../rs/crates/zonus-app-core/src/session.rs) (`Session::recover`); `zonus` [`gui_recovery.rs`](../rs/crates/zonus/src/gui_recovery.rs).

*Status: built 2026-12-23.*

When the app crashes, hangs or is killed, the work since the last save comes back: the next start
offers it, and **File ▸ Recover Unsaved** lists it until it is saved or discarded.

## What is kept

`<settings>/Recovery/<entry>/<unix milliseconds>/` is one state: `project.json` and
`project.history.json` as a folder bundle has them, and `state.json`, which says where the
project came from and where its media, peaks and freezes are. An entry is one project open in one
run of the app.

**Media is named, not copied.** It already is on disk, in the bundle, in an archive's unpacked
working dir or in the scratch folder of a project never saved. Two things used to delete it and now
ask the states first:

- the startup cleanup of the temp folders (`bundle::cleanup_stale_working_dirs`) spares the folders
  a state names;
- a save's media sweep is skipped while a state other than the open project's own names the same
  media folder: a take recorded before the crash is named by that state alone. The first save after
  the state is gone sweeps as before.

## When

- **Written** 2 s after the last edit, or 10 s after the first unwritten one while edits keep
  coming. Only an unsaved project is written, and only when it changed.
- **Off the message thread.** It takes a `GraphSnapshot` (shared values: about 11 ms for 200 tracks
  and 10,000 clips); the JSON, the history's fingerprint and the write happen on a thread of their
  own. A state is put together under another name and renamed into place, so an app that dies
  meanwhile leaves the state before it.
- **Five states an entry**: the last, and earlier ones at least five minutes apart, for when the
  last state is itself what brings the app down.
- **Removed** when the project is saved, or when the person answers Don't Save.

## Which entries are a crash's

The app holds a lock on its entry's `lock` file. The system lets go of it however the process ends,
so an entry with a free lock was left behind, and a second running copy of the app is never taken
for a crash.

## Recovering

- The question at the start is asked once per crash (`offered` in the entry). Later leaves the
  states in the menu.
- The recovered project is unsaved. Save writes where the project was, unless the project there was
  written after the state: then it asks where.
- The states it came from stay until it is **saved**. Closing it with Don't Save keeps them, so
  looking at one loses nothing. Saving an earlier state keeps the later ones.
- An archive whose working dir the system has cleaned is unpacked again.

## Limits

- Up to 10 s of edits can be lost, and everything since the last state when the app hangs.
- A recording under way is not in the project until it is stopped, so a crash loses it from the
  project; its raw file may remain in `<temp>/Zonus/Recording`.
- The audio of a project never saved is in the system's temp folder. It survives the app, but the
  system may clear that folder, at a restart of the computer for example.
- A plug-in's state is the one it last announced. The app does not ask every plug-in for it each
  time, as a save does, because a slow one would stall the window.

## Tests

`zonus-model/tests/recovery.rs`, `zonus-app-core/tests/recovery.rs` (one aborts a real process),
`zonus/src/gui_tests_recovery.rs`.
