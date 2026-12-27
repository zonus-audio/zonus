# Zonus — Rust workspace

The Zonus app. How it is built: [`../docs/ARCHITECTURE.md`](../docs/ARCHITECTURE.md).

**Licence:** GPL-3.0-only (the repository's root `LICENSE`).

## Crates

| crate | what | may depend on (Zonus crates) |
|---|---|---|
| `zonus-agent-protocol` | local agent requests, replies and discovery | — |
| `zonus-mcp` | standalone MCP stdio bridge for a running Zonus app | `zonus-agent-protocol` |
| `zonus-box` | document model: boxes, transactions, undo/redo, JSON with key order kept | — |
| `zonus-model` | the project: schema, bundle I/O, import, templates, presets; also the seconds↔samples seam (`time`, `boxtime`) and the plain timeline data (tempo, meter, markers, comps) the engine builds from | box, media |
| `zonus-engine` | real-time engine, offline render, the multi-clock bridge | box, model, media, `zonus-io-api`, `zonus-plugin-api` |
| `zonus-app-core` | app logic without a GUI | box, model, engine, media, the two `-api` crates |
| `zonus-device-chain` | the app's device factory: the device bundles in order, then the hosted plug-ins | `zonus-plugin-api`, `zonus-plugin-host` |
| `zonus-app-ui` | views on the own toolkit: render and delegate | app-core, `zonus-ui` |
| `zonus` | the binary: wires backends, hosting and UI | all except `zonus-mcp` |
| `tools/oracle` | compares the app with its recorded answers in the corpus | anything |
| `tools/checks` | `tests/layering.rs` enforces the column above; `tests/no_hardcoded_keys.rs` the keymap rule | — |

## The library repositories

The libraries (`zonus-io`, `zonus-plugin-host`, `zonus-media`, `zonus-ui`, `zonus-device-sdk`) are
separate repositories, listed with their pinned tags in `libs.toml`. Cargo reaches them through
`.deps/` (git-ignored):

```bash
scripts/libs.sh link                     # .deps/<repo> -> ../../<repo>: local working copies (main checkout)
scripts/libs.sh link <dir>               # the same from a worktree, with the clones' folder spelled out
scripts/libs.sh pin <dir>                # each a git worktree of the local clone at its pinned tag: what a
                                         # merge tests (only a moved pin rebuilds it; only a tag the
                                         # clone lacks is downloaded, from its `url`;
                                         # a clone left by `fetch` is replaced by a worktree)
scripts/libs.sh fetch                    # clone each at its pinned tag: a clean build; fails when a
                                         # tag no longer names the pinned `rev`
scripts/libs.sh status
```

Cargo cannot do this with git dependencies and a local `[patch]`: it contacts the remote before
it applies the patch. That is why this indirection exists.

## Building the app

`rust-toolchain.toml` pins the Rust version, and rustup installs it on first use. `../devices/` has
its own copy of the file; change both together.

```bash
scripts/build.sh                         # the app + the built-in devices, release
scripts/build.sh --no-devices            # the app alone: every built-in device is a stand-in
scripts/build.sh --debug                 # dev profile, Debug device bundle
scripts/build.sh --deps link             # .deps linked to the working copies first (also pin, fetch)
```

It pins `.deps/` to `libs.toml` (`libs.sh pin`, from a worktree too) unless it is linked to working
copies. It builds `zonus` and `zonus-mcp` and places them beside one another in the distribution.
It also builds `ZonusDevices.rust.clap` through `../devices/scripts/build-rust-bundle.sh` (with the
device checks, which `--no-checks` skips) and places it where the app finds the devices without
`ZONUS_RUST_DEVICES_CLAP`:

- macOS: `target/dist/<profile>/Zonus.app`, the bundle in `Contents/PlugIns/`, and the icon
  `Contents/Resources/Zonus.icns` made by `zonus icon` (the Dock icon's own rendering) and `iconutil`,
  re-registered with LaunchServices on every build so Finder does not keep a stale icon;
- elsewhere: `target/dist/<profile>/zonus/`, the bundle beside the binary.

The result is assembled afresh every run, so no device bundle outlives the build it came from. The
device bundle also stays in `../devices/build-rust/`, where the test suite finds it too.

## Working here

```bash
cargo test                               # includes the dependency rule
cargo deny check licenses bans sources
```

- Everything in the repository is English.
- Commit subjects follow `type(scope): sentence`.
- Source files stay under 1000 lines.
- Every new feature gets a GUI test over the real app in `gui-tests/` in the same piece
  of work ([`gui-tests/README.md`](gui-tests/README.md)): reached as a person reaches it, its
  outcome checked, `covers=` naming the feature. They run on request only:
  `scripts/gui-tests.sh` (all), `scripts/gui-tests.sh <suite>` or `<suite>.<test>`.
