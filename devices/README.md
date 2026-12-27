# Zonus native devices

This Rust workspace builds the 50 devices that ship with Zonus. The application loads
them through one CLAP factory named `ZonusDevices.rust.clap`.

- `crates/zonus-devices` contains the device processors, editors and factory.
- `crates/zonus-arp`, `zonus-fx` and `zonus-stretch` contain shared DSP and MIDI code.
- `crates/zonus-device-ui` contains controls and editor adapters shared with other bundles.
- `resources/presets` contains the embedded factory banks and their generation inputs.

From the Zonus checkout, populate `rs/.deps` with the pinned SDK and UI before building.
The device build script connects those libraries to `devices/.deps`. The source archive
contains the dependency sources and the necessary links.

```sh
./devices/scripts/build-rust-bundle.sh
cargo test --locked --manifest-path devices/Cargo.toml --workspace
```

The packaged bundle is under `devices/build-rust`. The bundle script checks its exports
and runs the native test suite against that binary. Tests exercise the pre-split CLAP
and state contract and compare synthetic output against the combined Rust reference.

The devices were ported from C++, and their comments and tests name how each is held to that
version. **Class A** is the project's own DSP: its output matches the C++ device within -90 dBFS.
**Class B** used a DSP library there and is written here from the published algorithm: it is held
to measured criteria, such as its frequency response, gain curve, decay and latency.

The native devices and their banks are GPL-3.0-only. The shared UI is available under
MIT OR Apache-2.0. See the [native license](LICENSE), [UI MIT license](crates/zonus-device-ui/LICENSE-MIT)
and [UI Apache license](crates/zonus-device-ui/LICENSE-APACHE).
