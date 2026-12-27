# Build Zonus from the source archive

The source archive includes the application, the 50-device native Rust bundle and the
five internal libraries at the tag commits listed in `rs/libs.toml`. Cargo resolves
the public registry dependencies from the workspace lockfiles.

From the extracted `zonus-source` directory, with Rust 1.93.1 or later (rustup
installs the version pinned in `rust-toolchain.toml`), Python 3.11 or later and the platform's native build dependencies installed, run:

```sh
./rs/scripts/build.sh --deps archive
```

On macOS this uses the Xcode command-line tools. On Debian trixie the Linux build
uses these system packages:

```sh
apt-get install build-essential pkg-config cmake libclang-dev python3 \
  libasound2-dev libjack-jackd2-dev libpipewire-0.3-dev mesa-vulkan-drivers libvulkan1
```

The distribution appears under `rs/target/dist/release`. On Linux, run the
included `install.sh` to install the application for your account.

`THIRD-PARTY-NOTICES.txt` indexes the license files under `licenses/`. The
index uses the Cargo artifacts from the application, MCP bridge and native
bundle builds and includes the notices for embedded assets and vendored native
code. Packaging reads the standard library's `COPYRIGHT-library.html` from the
Rust toolchain. Find the index and license files in `Zonus.app/Contents/Resources/`
on macOS and `<prefix>/opt/zonus/` after installing on Linux.

To run the native device checks without packaging the application:

```sh
./devices/scripts/build-rust-bundle.sh
cargo test --locked --manifest-path devices/Cargo.toml --workspace
```

The root `LICENSE` and `devices/LICENSE` cover the application and native
devices under GPL-3.0-only. The shared UI crate and SDK carry the MIT and Apache
2.0 texts. Dependency trees include their own notices.

## Build Z-FX with a local checkout

A local `./rs/scripts/build.sh` includes `ZonusZfx.clap` when the private checkout is present
at `devices/local/zonus-zfx`. The app uses that copy ahead of any per-user installation. The
local build can include a DynaCab file you supply at `devices/local/dyna_cabs_1p10.syx` or name
with `ZONUS_DYNACAB_LIBRARY`. Use `--no-zfx` to build the local app with only open devices.
The `--deps archive` mode always builds the open distribution.

## Install the optional Z-FX package

Place the separately distributed `ZonusZfx.clap` in your account's Zonus plug-in
directory. Create the directory if needed. Keep the entire `.clap` bundle together
on macOS.

| Platform | Installation path |
| --- | --- |
| macOS | `~/Library/Zonus/PlugIns/ZonusZfx.clap` |
| Linux | `~/.config/Zonus/PlugIns/ZonusZfx.clap` |
| Windows | `%APPDATA%\Zonus\PlugIns\ZonusZfx.clap` |

Restart Zonus and reopen the project. This version of Zonus needs a Z-FX
package of Zonus extension version 2. With any other version, Zonus reports
both extension versions and loads its native devices. A project saved while
Z-FX is unavailable retains the effect positions, state and automation. Playback
omits the missing effects and export asks for confirmation.

The Z-FX 0.1.0 release build starts without a cabinet library. A new Z-FX Cab
shows an import prompt and passes dry audio until you use **Import library…**
to open a `.zoncab` or a DynaCab 1.09 or 1.10 `.syx` file of your own. Save the
project to retain the selected responses. You can reopen it without the source
library.

Projects with embedded `.zoncab` captures need a Z-FX build that reads `.zoncab` libraries.
Live capture changes that alter latency need a Zonus build that handles CLAP device
reactivation and rebuilds latency compensation.
