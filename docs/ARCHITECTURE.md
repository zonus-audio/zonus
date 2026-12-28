# Architecture

How the Zonus app is structured: the repository, the crates and their dependency rule, the document
model, the engine and its threads, devices and plug-ins, the GUI, and how it is tested. It describes
the Rust app in `rs/`. Keep it accurate as the app grows: update it in the same commit as a change
to the structure.

It replaced a C++ app. Most of the design below was carried over from it on purpose: the box graph,
the derived runtime, seconds in the document and the real-time rules.

## The repository

| path | what |
|---|---|
| `rs/` | the app: a Cargo workspace (crates below), its scripts, the oracle and the GUI tests over the real app. |
| `devices/` | the 50 open native devices (`devices/crates`, a Cargo workspace), GPL-3.0-only, with `zonus-device-ui` under MIT OR Apache-2.0. The optional Z-FX devices are a separate proprietary package |
| `resources/` | icons and other assets the app embeds (`rs/crates/zonus-app-ui/build.rs`) |
| `scripts/` | the REAPER helper scripts |
| `docs/` | this file, the project format, and documents on single features |

The libraries the app builds against are **separate repositories**, pinned by tag in `rs/libs.toml`
and reached through `rs/.deps/` (`rs/scripts/libs.sh`, described in [`rs/README.md`](../rs/README.md)):

| repository | crates | what |
|---|---|---|
| `zonus-io` | `zonus-io-api`, `zonus-audio-io`, `zonus-midi-io` | audio and MIDI devices behind one API |
| `zonus-plugin-host` | `zonus-plugin-api`, `zonus-plugin-host` | hosting CLAP, VST3, AU, LV2 and JSFX behind one API, and the plug-in scanner |
| `zonus-media` | `zonus-media`, `zonus-wav` | media sources, import, peaks, resampling, time-stretch, tempo detection |
| `zonus-ui` | `zonus-ui`, `zonus-ui-winit`, `zonus-ui-wgpu`, `zonus-ui-testkit`, … | the GUI toolkit |
| `zonus-device-sdk` | `zonus-dsp`, `zonus-theme`, `zonus-device-sdk`, CLAP bindings and extensions | what the devices and the app share: DSP, the theme, the CLAP extensions |

## Crates and the dependency rule

| crate | what | may depend on (Zonus crates) |
|---|---|---|
| `zonus-box` | the document model: boxes, transactions, undo and redo, JSON with key order kept | — |
| `zonus-model` | the project: schema, bundle I/O, import, templates, presets; the seconds↔samples seam (`time`, `boxtime`) and the plain timeline data (tempo, meter, markers, comps) the engine builds from | box, media |
| `zonus-engine` | the real-time engine, offline render, the multi-clock bridge | box, model, media, `zonus-wav`, `zonus-dsp`, `zonus-io-api`, `zonus-plugin-api` |
| `zonus-app-core` | the app's logic without a GUI: commands and keymaps, view state, the dock layout, settings, editor models | box, model, engine, media, the two `-api` crates |
| `zonus-device-chain` | the app's device factory: the device bundles in order, then the hosted plug-ins | `zonus-plugin-api`, `zonus-plugin-host` |
| `zonus-app-ui` | the views on `zonus-ui`: they render app-core's state and report what the user did | app-core, `zonus-ui` |
| `zonus` | the binary: wires the backends, hosting and the views together; also the command line (`zonus play`, `zonus snapshot`, `zonus devices`, `zonus icon`) | anything |
| `tools/oracle` | compares the app with its recorded answers in the corpus | anything |
| `tools/checks` | the dependency rule and the key-literal rule, as tests | — |

`rs/tools/checks/tests/layering.rs` reads `cargo metadata` and fails on any edge between Zonus
crates outside this table. In particular `zonus-model` and `zonus-engine`
know nothing of a GUI, a concrete audio backend or a plug-in format: the engine sees devices through
`zonus-io-api` and plug-ins through `zonus-plugin-api`, each with a fake implementation for tests,
and only the binary names a concrete backend. Views never edit the project or touch the engine:
`zonus-app-ui` renders and delegates, and logic that edits belongs in `zonus-app-core` or the model.

## The document model: the box graph

The box graph is the source of truth (`zonus-box`).
A `BoxGraph` holds boxes, each a UUID, a type name and named `Value` properties; arrays of UUID
strings are the edges. Every edit is an op recorded in a transaction (transactions nest; an edit
outside one is its own), and the graph serializes to JSON. Undo, redo, save and load all come from
that one log, so a feature that edits the graph needs no save or undo code of its own.

- A `Value` keeps integers and doubles apart, text never turns into a number or back, and equality is
  exact. The JSON text and the undo log follow [`project-format.md`](project-format.md): a log is
  refused on load unless the SHA-256 of the graph matches the one stored with it. Logs of older
  formats are ignored.
- Arrays and objects in a `Value` are shared (`Arc`) and immutable: an edit builds a new value and
  sets it, so the undo record can never alias what is changed later.
- View state (selection, zoom, scroll, track height) goes through `BoxGraph::set_view_property`
  and is never undoable; the session's view state shared across panels is
  `zonus-app-core/src/view_state.rs`.
- The schema is hand-written typed helpers in `zonus-model/src/schema/`.
- **Times are stored in seconds**, in the file and in the graph. `zonus-model/src/boxtime.rs` is
  the only seam that converts to samples; no call site reads a time key off a box directly.

### The runtime is derived

The engine's tracks, clips, takes, comps and devices are built from the boxes, never edited by hand
(`zonus-engine/src/runtime.rs`, `runtime_clips.rs`, `runtime_automation.rs`, `runtime_devices.rs`).
After a structural edit the app rebuilds every track from the project at the stream's rate and block
size and hands the result to the audio thread; what the edit left as it was is not made again (every
device whose box still names it, with its instance and editor, the stretch renders, the media files
already open). A long media file is streamed through a few read-ahead windows, so each track, comp
lane and frozen track has a stream of its own: two readers of one file would push each other's
windows out, worst before a loop's end, where the loop's start is read ahead as well. Files short
enough to be read whole are shared. An edit of a control that changes no structure (gain, pan, mute, solo, arm,
monitoring, …) only writes the tracks' live values (`apply_live_params`).

A gesture writes the live value while it moves and commits one undoable edit on release
(`zonus-app-core/src/param_gesture.rs`).

## Threading

**The audio callback takes no locks, allocates nothing and touches no files.**

- **Structural edits** travel as a `Stage`, the tracks with every buffer sized for them, built on
  the message thread. The callback swaps it in at block start through a command ring, and hands the
  old one back on a second ring, so it is dropped on the message thread, never on the audio thread
  (`zonus-engine/src/live.rs`, `live_callback.rs`).
- **Without an audio device** a thread asks the callback for blocks at a device's pace and drops the
  sound (`zonus/src/audio_silent.rs`), because devices exist only in tracks built for a stream and
  the callback is what takes a stage over: editors open and the transport moves all the same.
- **Parameter edits** are atomics written in place (`atomic.rs`, the track parameters).
- **Parallel rendering:** a block's track tasks run as a dependency graph on a worker pool
  (`dag.rs`, `block_plan.rs`, `block_schedule.rs`, `worker_pool.rs`); each track pulls its inputs
  from its sources' published buffers in the order the serial engine made them, so the sum is bit
  for bit the serial one.
- **Render-ahead:** a thread with its own pool keeps a lookahead's worth of blocks rendered while the
  transport plays (`ahead_runner.rs`).
- **Recording:** the callback pushes into a lock-free ring per input; a shared disk thread drains
  them into their files. Files are opened on the message thread before a pass starts; a full ring
  drops the block and counts it (`recorder.rs`, `live_record.rs`).
- **Devices' main-thread work** (CLAP's `request_callback`, timers, an editor's parameter moves
  written to its box) runs in the message thread's turn (`device_pump.rs`).
- A debug allocator counts every allocation made on a thread while it is marked real-time
  (`rt_guard.rs`); the tests install it.

## Audio and MIDI devices

`zonus-audio-io` implements `zonus-io-api` per OS: CoreAudio on macOS; PipeWire, JACK and ALSA on
Linux; ASIO® and WASAPI on Windows. `zonus-midi-io` does the same for MIDI, on Windows through WinMM. The
engine on a device is `zonus/src/audio.rs`, shared by the app and `zonus play`.

<img src="../resources/logos/asio/ASIO-compatible-logo-Steinberg-TM-BW.png" alt="ASIO Compatible" width="110">

ASIO is a registered trademark of Steinberg Media Technologies GmbH. Its logo must stand wherever a page or
window names ASIO (`resources/logos/asio/README.md`); in the app it is in Audio Settings and About Zonus while ASIO is the driver (`asio_logo.rs`).

The **multi-clock bridge** (`zonus-engine/src/device_pool.rs`, `live_bridge.rs`) joins extra devices on their own clocks to the master
device: a satellite input is resampled at a ratio a drift controller keeps adjusting and appended
after the master's inputs; a satellite output is the mirror. Real multi-device hardware has not been
checked yet.

## Devices and plug-ins

One unified track type: an instrument is just an FX, and a folder is derived (a track is a folder
when another track's `parent` points at it). FX chains are recursive serial and parallel trees.

**Built-in devices** are a CLAP bundle, `ZonusDevices.rust.clap`, built from `devices/` by
`devices/scripts/build-rust-bundle.sh` and packaged with the app by `rs/scripts/build.sh`. The app
looks for it at `ZONUS_RUST_DEVICES_CLAP`, then beside the binary, then in a macOS app's
`Contents/PlugIns/` (`zonus-device-chain`). The optional `ZonusZfx.clap` comes after it; a bundle whose
extension version is not the app's is refused with a message. The devices speak to the host through
CLAP and the Zonus CLAP extensions (`zonus-device-sdk`); the app reaches them through
`zonus-plugin-api` as it reaches any plug-in. See [`devices/README.md`](../devices/README.md).

**Hosted plug-ins:** `zonus-plugin-host` hosts CLAP, VST3, AU (macOS), LV2 and JSFX (through ysfx).
Its `formats` module is the one list of formats, which the app and the scanner both read. Every
plug-in file is scanned in a child process (the binary itself, with `--one`), so a plug-in that
crashes takes the child, not the app; the result is cached in the settings folder
(`zonus/src/gui_plugins.rs`). A project names a hosted plug-in by its format and the ID the format gives it
([`project-format.md`](project-format.md)).

## The GUI

`zonus-ui` is the app's own toolkit: a retained widget tree that redraws only what changed, on winit
windows and a wgpu renderer; device editors open in native containers. Its own design document is
`docs/architecture.md` in that repository.

- `zonus-app-core` holds the state and the logic of every panel (arrangement, mixer, FX chains,
  piano roll, browser, settings pages, …), testable without a window.
- `zonus-app-ui` turns that state into widgets and reports what the user did as app-core events.
- The binary (`zonus/src/gui*.rs`) hosts the views in windows: menus, toolbars and keys become
  commands (`gui_dispatch.rs`), the dock layout's gestures are applied, and the open project is on
  the engine (`gui_project.rs`). What it asks of the platform goes through a `Host` trait
  (`gui_host.rs`); a test harness is the other `Host`, so the in-process GUI tests drive the app's
  own path through its actions.
- Keys and modifiers come from the keymap, never from literals in a view;
  `rs/tools/checks/tests/no_hardcoded_keys.rs` enforces it.

## Settings and project files

**Settings** live in the user application-data folder plus `Zonus/` (`~/Library/Zonus` on macOS,
`~/.config/Zonus` on Linux, `%APPDATA%\Zonus` on Windows; `ZONUS_SETTINGS_DIR` overrides it):
`settings.json`, `ui.json`, the plug-in scan's cache. Keys and values keep their names and their order
across releases, and a key this version does not know is kept and written back
(`zonus-app-core/src/ui_settings.rs`).

**A project** is a `<name>.zproj` folder bundle: `project.json` (the manifest and the graph),
`project.history.json` (the undo log), `media/`, `peaks/`, `freeze/`, `renders/`. A `.zonus` file is a
zip of the same layout ([`project-format.md`](project-format.md)); anything older than format 4 is
refused with a message. Everything a project must keep goes
inside the bundle (`zonus-model/src/bundle/`).

**Unsaved work** is kept in `Recovery/` in the settings folder while a project is edited, and offered
after a crash ([`crash-recovery-design.md`](crash-recovery-design.md)).

## Testing

| what | where | runs |
|---|---|---|
| unit and integration tests | each crate's `src/` and `tests/` | `cargo test --workspace` in `rs/` |
| in-process GUI tests | `rs/crates/zonus/src/gui_tests*.rs`, against a test `Host` and a headless GPU | `cargo test` |
| the crate rule and the key-literal rule | `rs/tools/checks/tests/` | `cargo test` |
| the oracle: the app against its recorded answers | `rs/tools/oracle`, on the corpus outside the repository | `cargo test -p oracle`; skips where the corpus is missing |
| GUI tests over the real app | `rs/gui-tests/`, macOS | on request only ([`rs/gui-tests/README.md`](../rs/gui-tests/README.md)) |
| the Rust devices | `devices/crates/*/tests`, recorded reference renders and the contract snapshot | `cargo test --workspace` in `devices/` |

The **oracle** compares the app with answers recorded in the corpus (`zonus-oracle-corpus-4`, private,
outside the repository): what it makes of each project, script, imported session and MIDI file as
canonical JSON, and renders with the real device bundle by their peak difference against a floor in
dBFS. `ZONUS_ORACLE_RECORD=1` records them again
after a change that is meant.

The engine's real-time rules are tested with the allocation guard; the engine with a fake device
and fake plug-ins (`zonus-io-api`, `zonus-plugin-api`).

## Conventions

- Source files stay under **1000 lines**, 600 as the target; a long module is split along a named
  seam (`arrangement_*.rs`, `gui_*.rs`).
- Everything in the repository is English. Commit subjects follow `type(scope): sentence`.
- The relevant `docs/*.md` is updated in the same commit as the code.
- `cargo clippy --workspace --all-targets -- -D warnings` stays clean, and `cargo deny` checks
  licences, bans, sources and advisories (`rs/deny.toml`).
- `rs/vendor/` holds patched copies of crates (`rs/vendor/README.md`: what, why, when each goes).
  `cargo deny` does not check them for advisories.
