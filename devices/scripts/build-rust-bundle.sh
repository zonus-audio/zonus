#!/usr/bin/env bash
# ---------------------------------------------------------------------------
# Build the 50-device Rust CLAP bundle under devices/build-rust/.
# Usage: devices/scripts/build-rust-bundle.sh [--debug] [--no-checks] [--cargo-messages FILE]
# The app distributes this bundle as ZonusDevices.rust.clap.
set -euo pipefail

DEVICES="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
PROFILE="release"
CHECKS=1
CARGO_MESSAGES=""
while [[ $# -gt 0 ]]; do
    case "$1" in
        --debug)     PROFILE="debug" ;;
        --no-checks) CHECKS=0 ;;
        --cargo-messages) CARGO_MESSAGES="${2:?--cargo-messages needs a file}"; shift ;;
        *) echo "error: unknown argument '$1'" >&2; exit 2 ;;
    esac
    shift
done

command -v cargo >/dev/null 2>&1 || { echo "error: no cargo on PATH" >&2; exit 1; }
# The libraries are the checkouts the Rust app is pinned to (rs/libs.toml, filled by rs/scripts/libs.sh,
# which rs/scripts/build.sh runs first). devices/.deps is ignored by git, so a fresh checkout or
# worktree has none: link it to rs/.deps rather than fail. A .deps someone linked by hand is kept.
mkdir -p "$DEVICES/.deps"
for lib in zonus-device-sdk zonus-ui; do
    if [[ ! -e "$DEVICES/.deps/$lib/Cargo.toml" && -e "$DEVICES/../rs/.deps/$lib/Cargo.toml" ]]; then
        rm -rf "$DEVICES/.deps/$lib"
        case "$(uname -s)" in
            # Git Bash's ln -s copies the tree; a copy puts each crate at two paths, which the
            # notice packaging refuses. A junction is a real link and needs no admin rights.
            MINGW*|MSYS*|CYGWIN*)
                powershell.exe -NoProfile -Command "New-Item -ItemType Junction \
                    -Path '$(cygpath -w "$DEVICES/.deps/$lib")' \
                    -Target '$(cygpath -w "$(cd "$DEVICES/../rs/.deps/$lib" && pwd)")'" >/dev/null ;;
            *) ln -s "$(cd "$DEVICES/../rs/.deps/$lib" && pwd)" "$DEVICES/.deps/$lib" ;;
        esac
    fi
    [[ -e "$DEVICES/.deps/$lib/Cargo.toml" ]] || { echo "error: no $lib: run rs/scripts/libs.sh pin (or build.sh) first, or link it into devices/.deps (see devices/README.md)" >&2; exit 1; }
done

args=(build --locked -p zonus-devices --manifest-path "$DEVICES/Cargo.toml")
[[ "$PROFILE" == "release" ]] && args+=(--release)
# rustup reads rust-toolchain.toml from the current folder, not from --manifest-path.
if [[ -n "$CARGO_MESSAGES" ]]; then
    (cd "$DEVICES" && cargo "${args[@]}" --message-format=json-render-diagnostics) > "$CARGO_MESSAGES"
else
    (cd "$DEVICES" && cargo "${args[@]}")
fi

OUT="$DEVICES/build-rust/ZonusDevices.clap"
rm -rf "$OUT"
mkdir -p "$DEVICES/build-rust"
case "$(uname -s)" in
    Darwin)
        LIB="$DEVICES/target/$PROFILE/libzonus_devices.dylib"
        mkdir -p "$OUT/Contents/MacOS"
        cp "$LIB" "$OUT/Contents/MacOS/ZonusDevices"
        # The install name of a cdylib is its build path; the bundle's binary is loaded by path.
        install_name_tool -id "@rpath/ZonusDevices" "$OUT/Contents/MacOS/ZonusDevices" 2>/dev/null || true
        cat > "$OUT/Contents/Info.plist" <<PLIST
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
    <key>CFBundleExecutable</key>        <string>ZonusDevices</string>
    <key>CFBundleIdentifier</key>        <string>eu.zonus.devices</string>
    <key>CFBundleName</key>              <string>Zonus Devices</string>
    <key>CFBundlePackageType</key>       <string>BNDL</string>
    <key>CFBundleSignature</key>         <string>????</string>
    <key>CFBundleVersion</key>           <string>0.1.0</string>
    <key>CFBundleShortVersionString</key><string>0.1.0</string>
</dict>
</plist>
PLIST
        # install_name_tool invalidates the linker's ad-hoc signature; Apple silicon refuses an unsigned one.
        codesign --force --sign - "$OUT" >/dev/null ;;
    *)
        # A cdylib is libzonus_devices.so on Linux, zonus_devices.dll (no lib prefix) on Windows.
        LIB="$DEVICES/target/$PROFILE/libzonus_devices.so"
        case "$(uname -s)" in MINGW*|MSYS*|CYGWIN*) LIB="$DEVICES/target/$PROFILE/zonus_devices.dll" ;; esac
        cp "$LIB" "$OUT" ;;
esac

# Check the exports, compatibility contract and DSP of the packaged bundle.
if [[ $CHECKS -eq 1 ]]; then
    case "$(uname -s)" in
        Darwin) BINARY="$OUT/Contents/MacOS/ZonusDevices" ;;
        *)      BINARY="$OUT" ;;
    esac
    "$DEVICES/scripts/check-plugin-exports.sh" "$BINARY"
    (cd "$DEVICES" && ZONUS_RUST_BUNDLE="$OUT" cargo test --locked -p zonus-devices --manifest-path "$DEVICES/Cargo.toml")
fi

echo "bundle: $OUT"
