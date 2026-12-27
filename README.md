# Zonus

A free, open source digital audio workstation (DAW) for **macOS, Linux and Windows**. It records,
edits and mixes audio and MIDI in one window. Built in **Rust**, on its own GUI toolkit, audio I/O
and plug-in host. The website is [zonus.eu](https://zonus.eu).

> **Status: 1.0.0-beta.1 is being prepared**, the first public version. Zonus records audio and MIDI
> (loop-record with takes → comping), edits audio clips non-destructively with a Smart Tool and MIDI
> clips in a piano roll, and hosts VST3, LV2, CLAP, AU (macOS) and JSFX plugins
> alongside its own 50 devices on a recursive serial/parallel FX graph. It has
> an interactive mixer with sends and VCA groups, a tempo map with auto-tempo
> detection, time-stretch and pitch with **warp markers**, parameter automation for
> native devices and hosted plugins, MIDI control surfaces, and a dockable
> split-tree UI with an **Inspector** and a media and preset **Browser**. What is left for 1.0 is
> importing from other DAWs (REAPER first) and hardware verification. See the
> [roadmap](#roadmap) below.

## Why these choices

| Decision | Choice | Rationale |
|---|---|---|
| Language | Rust | Real-time safety and threading checked by the compiler, one toolchain on every OS. |
| GUI | Own toolkit (`zonus-ui`, winit + wgpu) | A retained widget tree that redraws only what changed, and device editors in native containers. |
| Audio I/O | Own backends (`zonus-io`) | CoreAudio on macOS; PipeWire, JACK and ALSA on Linux; WASAPI and ASIO® on Windows, with MIDI through WinMM — behind one API the engine is tested against with a fake. |
| Plugin formats | VST3, LV2, CLAP, AU (macOS), JSFX | VST3 = cross-platform standard; LV2 = Linux-native; CLAP = modern open standard, and the format of Zonus's own devices; AU because imported sessions carry AU instruments; JSFX (through [ysfx](https://github.com/jpcima/ysfx)) because it is the one kind of REAPER effect that travels with a session. |
| Build | Cargo | The app is one Cargo workspace (`rs/`); the libraries it builds against are separate repositories pinned by tag in `rs/libs.toml`. |

**License note:** the application and the 50 native devices in `devices/` are
GPL-3.0-only ([LICENSE](LICENSE), [devices/LICENSE](devices/LICENSE)); the shared
device UI crate `devices/crates/zonus-device-ui` is MIT OR Apache-2.0. The optional
Z-FX devices are a separate proprietary package outside this repository; Zonus runs
without them.

## Building

Requires Rust (rustup installs the version pinned in `rust-toolchain.toml`) and access to the library repositories
listed in `rs/libs.toml`, which `--deps fetch` clones:

```bash
rs/scripts/build.sh --deps fetch                # the app + the built-in devices, release
rs/scripts/build.sh --deps fetch --debug        # dev profile, Debug device bundle
rs/scripts/build.sh --deps fetch --no-devices   # the app alone: every built-in device is a stand-in
```

The script fills `rs/.deps/` with the libraries at their pinned tags (without `--deps fetch`
from local clones beside the checkout), builds the `zonus` binary, builds the device bundle
`ZonusDevices.rust.clap` from `devices/`, and puts the two together where the app finds
the devices on its own: `rs/target/dist/<profile>/Zonus.app` on macOS,
`rs/target/dist/<profile>/zonus/` elsewhere. [rs/README.md](rs/README.md) explains the
library repositories and the `.deps/` indirection.

### Tests

```bash
cd rs
cargo test --workspace                                  # the app, the oracle, the checks
cargo clippy --workspace --all-targets -- -D warnings
cargo deny check licenses bans sources advisories
```

The devices are a workspace of their own (`cd devices && cargo test --workspace`).
The oracle tests compare the app with its recorded answers, kept in a
private corpus outside the repository; they skip where it is missing.

### Linux prerequisites

On Debian/Ubuntu (the list CI installs):

```bash
sudo apt install build-essential pkg-config libasound2-dev libjack-jackd2-dev \
  libpipewire-0.3-dev libclang-dev mesa-vulkan-drivers libvulkan1
```

The audio backends are native **PipeWire**, **JACK** and **ALSA**; JACK and the X11,
Wayland and fontconfig libraries are loaded at run time, so their headers are not needed.
`rs/scripts/install-linux.sh` installs a built app for the desktop.

### Continuous integration

GitHub Actions ([ci.yml](.github/workflows/ci.yml)) runs clippy, the tests and `cargo deny` for the
app and for the devices on Linux, for every pull request and every push to `main`. The same
job runs on macOS and Windows when started by hand, and builds a package.

### Releases

A tag `v<version>` on `main` starts [release.yml](.github/workflows/release.yml):

1. It refuses a tag that differs from the version in `rs/Cargo.toml`, or a version without
   `docs/release-notes/<version>.md`.
2. It runs the checks and builds the package on macOS, Linux and Windows
   (`rs/scripts/pack-release.sh`: `Zonus-<version>-<system>-<processor>`), and packs the source of the
   app and its libraries.
3. It makes a **draft** release with these files, their `SHA256SUMS` and the notes; a version with a
   suffix such as `-beta.1` becomes a pre-release. A maintainer looks at the draft and publishes it.

Started by hand, the workflow is a rehearsal: the same files, kept as the artifact
`release-<version>` of the run for three days, and no release.

> Builds have no developer's signature for now — macOS: open the app once, then *System Settings →
> Privacy & Security → Open Anyway* past Gatekeeper (macOS 14 and older: right-click → *Open*);
> Windows: *More info → Run anyway* past SmartScreen. Code signing / notarization needs
> paid developer accounts and is a planned follow-up.

### Versioning

The version is **`MAJOR.MINOR.PATCH`**, with a suffix such as `-beta.1` before a stable version
(shown in **Help → About**). It is set by hand in `rs/Cargo.toml` (`[workspace.package] version`). The
first public version is **1.0.0-beta.1**.

## Project layout

```
rs/             the app — a Cargo workspace
  crates/zonus-box         transactional box-graph document model (undo/redo, JSON)
  crates/zonus-model       the project: schema, bundle I/O, import, templates, presets
  crates/zonus-engine      the real-time engine, offline render, the multi-clock bridge
  crates/zonus-app-core    the app's logic without a GUI
  crates/zonus-app-ui      the views on the zonus-ui toolkit
  crates/zonus-device-chain the built-in device bundles and hosted plug-ins, in order
  crates/zonus             the binary: windows, audio devices, hosting, command line
  tools/oracle             compares the app with its recorded answers
  tools/checks             the crate dependency rule and the key-literal rule
  gui-tests/               GUI tests over the real app (macOS, on request)
  scripts/                 build, library pins, GUI tests, Linux install
devices/        the 50 native devices (GPL-3.0-only), built into ZonusDevices.rust.clap
  crates/       the device crates and the shared device UI
resources/      icons and assets the app embeds
scripts/        REAPER helper scripts
docs/
  ARCHITECTURE.md             crates, document model, threading, and design decisions
  project-format.md           what a project holds on disk
  crash-recovery-design.md    how unsaved work is kept and offered again
  ai-mcp-usage.md             connecting an MCP client to Zonus
  source-archive-build.md     building from the source archive
```

## Roadmap

**Built so far** (each minor version is a theme)
- Recording — arm, monitor, punch, count-in, **loop-record with takes → comping**; MIDI recording
- Clip editing — the non-destructive Smart Tool (move/trim, fades, crossfades, split/glue,
  gain/reverse/mute, loop, ripple); time-stretch, transpose and **warp markers**; clips,
  takes and comps that follow the tempo
- MIDI — input and output, clips, piano roll and event list, CC lanes and quantise,
  instrument hosting, MIDI files in and out, hardware control surfaces
- FX — recursive serial/parallel graph; **50 native devices**;
  VST3 / LV2 / CLAP / AU / JSFX hosting with out-of-process scanning; presets and a
  preset browser across devices; freeze / bounce
- Automation — parameter lanes for native devices and hosted plugins
- Mixer — faders/pan, mute/solo, sends/aux (pre/post), VCA track groups, channel-strip skins
- Tempo map with ramps, **auto-tempo** and bar detection from a clip
- Project — box-graph document model with undo/redo; `.zproj` folder bundles and
  `.zonus` archives; track templates
- UI — dockable split-tree layout, multi-window, workspaces, **Inspector**, **Browser**,
  global UI scale

**Next**
- **1.0 Full DAW** — everything above stable and hardware-verified, plus portability:
  importing sessions from other DAWs (REAPER first) and multi-device I/O verified on
  hardware
- **1.1 Harmony** — a chord lane for the project and per track, and devices that
  follow the harmony
- **Later** — control-surface feedback (motorised faders / LEDs)

See [docs/ARCHITECTURE.md](docs/ARCHITECTURE.md) for the design in depth.

## Helping Zonus

Zonus is free and open source (GPLv3). Ways to help:

- **Report bugs** and rough edges via the issue tracker.
- **Test on your hardware** — especially audio I/O across devices and drivers; the
  multi-clock bridge (roadmap Phase 3) still needs on-hardware verification.

Pull requests are not accepted yet; [CONTRIBUTING.md](CONTRIBUTING.md) says why.
Report a security problem privately, as [SECURITY.md](SECURITY.md) describes.

<img src="resources/logos/asio/ASIO-compatible-logo-Steinberg-TM-BW.png" alt="ASIO Compatible" width="110">

ASIO is a registered trademark of Steinberg Media Technologies GmbH.
