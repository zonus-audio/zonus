#!/usr/bin/env bash
# ---------------------------------------------------------------------------
# Build the app, MCP bridge, native devices and the local Z-FX checkout when present.
#
# Usage: rs/scripts/build.sh [--debug] [--no-devices] [--no-zfx] [--rust-devices]
#                            [--no-checks] [--deps auto|pin|link|fetch|archive]
#
# archive uses the staged libraries and only packages the open devices.
# pin and link resolve libraries relative to the main checkout.
# no-checks skips the device bundle tests for a development build.
# The build assembles a fresh distribution under rs/target/dist/<profile>.
set -euo pipefail

RS="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
ROOT="$(cd "$RS/.." && pwd)"

PROFILE="release"
WITH_DEVICES=1
WITH_ZFX=1
CHECKS=1
DEPS="auto"
while [[ $# -gt 0 ]]; do
    case "$1" in
        --debug)       PROFILE="debug" ;;
        --no-devices) WITH_DEVICES=0 ;;
        --no-zfx)     WITH_ZFX=0 ;;
        --rust-devices) : ;;
        --no-checks)  CHECKS=0 ;;
        --deps)       DEPS="${2:-}"; shift ;;
        --deps=*)     DEPS="${1#--deps=}" ;;
        -h|--help)    sed -n '2,10p' "$0"; exit 0 ;;
        *)            echo "error: unknown argument '$1'" >&2; sed -n '2,10p' "$0" >&2; exit 2 ;;
    esac
    shift
done

command -v cargo >/dev/null 2>&1 || { echo "error: no cargo on PATH" >&2; exit 1; }
python3 -c 'import tomllib' 2>/dev/null || { echo "error: Python 3.11+ is required for packaging notices" >&2; exit 1; }
# rustup reads rust-toolchain.toml from the current folder, not from --manifest-path.
RUST_NOTICES="$(cd "$RS" && "${RUSTC:-rustc}" --print sysroot)/share/doc/rust/COPYRIGHT-library.html"
[[ -s "$RUST_NOTICES" ]] || { echo "error: Rust standard-library notices missing at $RUST_NOTICES" >&2; exit 1; }
PACKAGING="$(mktemp -d "${TMPDIR:-/tmp}/zonus-package.XXXXXX")"
trap 'rm -rf "$PACKAGING"' EXIT

# The directory the library repositories sit in: the main checkout's parent. From a worktree
# under .claude/worktrees/ that is not ROOT's parent, so ask git where the main checkout is.
library_clones_dir() {
    local git_dir
    git_dir="$(git -C "$ROOT" rev-parse --path-format=absolute --git-common-dir)" || return
    (cd "$git_dir/../.." && pwd)
}

echo ">> 1/4  the library repositories (rs/.deps, mode: $DEPS)"
case "$DEPS" in
    auto)
        # Linked working copies are a deliberate choice: keep them. Anything else is pinned;
        # a worktree already at its tag is left alone by libs.sh, so this costs nothing.
        linked=1
        for r in $(sed -n 's/^\[\(.*\)\]$/\1/p' "$RS/libs.toml"); do
            [[ -L "$RS/.deps/$r" && -e "$RS/.deps/$r/Cargo.toml" ]] || linked=0
        done
        if [[ $linked -eq 1 ]]; then
            "$RS/scripts/libs.sh" status
        else
            clones_dir="$(library_clones_dir)"
            "$RS/scripts/libs.sh" pin "$clones_dir"
        fi ;;
    pin|link)
        clones_dir="$(library_clones_dir)"
        "$RS/scripts/libs.sh" "$DEPS" "$clones_dir" ;;
    fetch) "$RS/scripts/libs.sh" fetch ;;
    archive)
        for lib in $(sed -n 's/^\[\(.*\)\]$/\1/p' "$RS/libs.toml"); do
            [[ -f "$RS/.deps/$lib/Cargo.toml" ]] || {
                echo "error: missing archived dependency $lib" >&2
                exit 1
            }
        done ;;
    *) echo "error: --deps takes auto, pin, link, fetch or archive" >&2; exit 2 ;;
esac

echo ">> 2/4  the app and MCP bridge (cargo, $PROFILE)"
cargo_args=(build --locked --manifest-path "$RS/Cargo.toml" --message-format=json-render-diagnostics)
[[ "$PROFILE" == "release" ]] && cargo_args+=(--release)
# Two builds, not one with both packages: built together, Cargo would unify features, and the
# bridge's `schema` feature of zonus-agent-protocol (schemars) would enter the app's binary.
(cd "$RS" && cargo "${cargo_args[@]}" -p zonus) > "$PACKAGING/zonus.jsonl"
(cd "$RS" && cargo "${cargo_args[@]}" -p zonus-mcp) > "$PACKAGING/zonus-mcp.jsonl"
notice_builds=(--build zonus "$PACKAGING/zonus.jsonl" --build zonus-mcp "$PACKAGING/zonus-mcp.jsonl")
EXE=""
case "$(uname -s)" in MINGW*|MSYS*|CYGWIN*) EXE=".exe" ;; esac
BINARY="$RS/target/$PROFILE/zonus$EXE"
MCP_BINARY="$RS/target/$PROFILE/zonus-mcp$EXE"
for binary in "$BINARY" "$MCP_BINARY"; do
    [[ -x "$binary" ]] || { echo "error: built no $binary" >&2; exit 1; }
done

RUST_BUNDLE=""
if [[ $WITH_DEVICES -eq 1 ]]; then
    echo ">> 3/4  the Rust devices (ZonusDevices.rust.clap, $PROFILE)"
    rust_args=(); [[ "$PROFILE" == "debug" ]] && rust_args+=(--debug)
    [[ $CHECKS -eq 0 ]] && rust_args+=(--no-checks)
    "$ROOT/devices/scripts/build-rust-bundle.sh" --cargo-messages "$PACKAGING/devices.jsonl" ${rust_args[@]+"${rust_args[@]}"}
    RUST_BUNDLE="$ROOT/devices/build-rust/ZonusDevices.clap"
    [[ -e "$RUST_BUNDLE" ]] || { echo "error: built no $RUST_BUNDLE" >&2; exit 1; }
    notice_builds+=(--build ZonusDevices.rust.clap "$PACKAGING/devices.jsonl")
fi
[[ $WITH_DEVICES -eq 1 ]] || echo ">> 3/4  the devices: skipped (--no-devices)"

ZFX_BUNDLE=""
ZFX_DYNACAB=""
if [[ $WITH_DEVICES -eq 1 && $WITH_ZFX -eq 1 && "$DEPS" != "archive" ]]; then
    zfx="$ROOT/devices/local/zonus-zfx/devices"
    # The private checkout is ignored by Git and normally lives in the main checkout.
    if [[ ! -x "$zfx/scripts/build-zfx-bundle.sh" ]] &&
        main_checkout="$(git -C "$ROOT" rev-parse --path-format=absolute --git-common-dir 2>/dev/null)"; then
        zfx="$(dirname "$main_checkout")/devices/local/zonus-zfx/devices"
    fi
    if [[ -x "$zfx/scripts/build-zfx-bundle.sh" ]]; then
        echo "       the local Z-FX devices (ZonusZfx.clap, $PROFILE)"
        python3 "$zfx/scripts/pin-zfx-dependencies.py" "$RS/.deps"
        zfx_args=(--local --cargo-messages "$PACKAGING/zfx.jsonl")
        zfx_output="local"
        if [[ "$PROFILE" == "debug" ]]; then
            zfx_args+=(--debug)
            zfx_output="local-debug"
        fi
        [[ $CHECKS -eq 0 ]] && zfx_args+=(--no-checks)
        dynacab="${ZONUS_DYNACAB_LIBRARY:-}"
        if [[ -z "$dynacab" && ! -f "$zfx/local/dyna_cabs_1p10.syx" ]]; then
            for candidate in "$ROOT/devices/local/dyna_cabs_1p10.syx" "$zfx/../../dyna_cabs_1p10.syx"; do
                if [[ -f "$candidate" ]]; then
                    dynacab="$candidate"
                    break
                fi
            done
        fi
        ZONUS_DYNACAB_LIBRARY="$dynacab" "$zfx/scripts/build-zfx-bundle.sh" "${zfx_args[@]}"
        zfx_output="$zfx/build-zfx/$zfx_output"
        ZFX_BUNDLE="$zfx_output/ZonusZfx.clap"
        [[ -e "$ZFX_BUNDLE" ]] || { echo "error: built no $ZFX_BUNDLE" >&2; exit 1; }
        [[ ! -f "$zfx_output/dyna_cabs_1p10.syx" ]] || ZFX_DYNACAB="$zfx_output/dyna_cabs_1p10.syx"
    else
        echo "       Z-FX skipped (private checkout not present)"
    fi
fi

echo ">> 4/4  putting them together"
NOTICES="$PACKAGING/notices"
python3 "$RS/scripts/package-notices.py" "$NOTICES" "$RUST_NOTICES" "${notice_builds[@]}"
if [[ -n "$ZFX_BUNDLE" ]]; then
    # The private build can use separate copies of the SDK and UI. Its inventory stays separate.
    python3 "$RS/scripts/package-notices.py" "$NOTICES/Z-FX" "$RUST_NOTICES" \
        --cargo-only --build ZonusZfx.clap "$PACKAGING/zfx.jsonl"
fi
DIST="$RS/target/dist/$PROFILE"
case "$(uname -s)" in
    Darwin)
        OUT="$DIST/Zonus.app"
        rm -rf "$OUT"
        mkdir -p "$OUT/Contents/MacOS" "$OUT/Contents/Resources"
        cp "$BINARY" "$MCP_BINARY" "$OUT/Contents/MacOS/"
        cp -R "$NOTICES/." "$OUT/Contents/Resources/"
        # The icon Finder and the Dock show before the app runs, rendered by the code that draws
        # the running app's Dock icon (`zonus icon`), so the two are the same picture.
        ICONSET="$DIST/Zonus.iconset"
        rm -rf "$ICONSET"
        "$BINARY" icon "$ICONSET"
        iconutil -c icns -o "$OUT/Contents/Resources/Zonus.icns" "$ICONSET"
        rm -rf "$ICONSET"
        VERSION="$(sed -n 's/^version *= *"\(.*\)"/\1/p' "$RS/Cargo.toml" | head -1)"
        VERSION="${VERSION%%-*}" # numbers only in Info.plist; About shows the whole
        # The identifier is final: macOS ties the microphone permission to it. The usage text is
        # required: without it macOS refuses the app any audio input. Window restoration is off as in the C++ app
        # (src/CMakeLists.txt): Zonus restores its own layout, and after a crash macOS would ask
        # at every launch whether to reopen windows it has nothing of ours for.
        cat > "$OUT/Contents/Info.plist" <<EOF
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
    <key>CFBundleExecutable</key>            <string>zonus</string>
    <key>CFBundleIconFile</key>              <string>Zonus</string>
    <key>CFBundleIdentifier</key>            <string>eu.zonus.app</string>
    <key>CFBundleName</key>                  <string>Zonus</string>
    <key>CFBundlePackageType</key>           <string>APPL</string>
    <key>CFBundleShortVersionString</key>    <string>${VERSION:-0.0.0}</string>
    <key>CFBundleVersion</key>               <string>${VERSION:-0.0.0}</string>
    <key>NSHighResolutionCapable</key>       <true/>
    <key>NSMicrophoneUsageDescription</key>  <string>Zonus needs microphone access to record audio.</string>
    <key>NSQuitAlwaysKeepsWindows</key>      <false/>
</dict>
</plist>
EOF
        mkdir -p "$OUT/Contents/PlugIns"
        [[ -n "$RUST_BUNDLE" ]] && cp -R "$RUST_BUNDLE" "$OUT/Contents/PlugIns/ZonusDevices.rust.clap"
        [[ -n "$ZFX_BUNDLE" ]] && cp -R "$ZFX_BUNDLE" "$OUT/Contents/PlugIns/ZonusZfx.clap"
        [[ -n "$RUST_BUNDLE" || -n "$ZFX_BUNDLE" ]] || rmdir "$OUT/Contents/PlugIns"
        # The linker signs only the executable. Sealed as a whole, without a developer account, or
        # macOS refuses a downloaded copy with no way to allow it. Inner code is signed first.
        codesign --force --sign - "$OUT/Contents/MacOS/zonus-mcp"
        codesign --force --sign - "$OUT"
        codesign --verify --deep --strict "$OUT"
        # The bundle is recreated at the same path, and Finder keeps the icon it cached for that
        # path -- the generic one it drew while the folder was still empty. A new modification
        # date on the bundle and a forced LaunchServices registration make it read Zonus.icns.
        touch "$OUT"
        /System/Library/Frameworks/CoreServices.framework/Frameworks/LaunchServices.framework/Support/lsregister \
            -f "$OUT" || echo "warning: lsregister failed; Finder may show a stale icon" >&2
        RUN="open \"$OUT\"   (or \"$OUT/Contents/MacOS/zonus\" to see its output)" ;;
    *)
        OUT="$DIST/zonus"
        rm -rf "$OUT"
        mkdir -p "$OUT"
        cp "$BINARY" "$MCP_BINARY" "$OUT/"
        cp -R "$NOTICES/." "$OUT/"
        [[ -n "$RUST_BUNDLE" ]] && cp -R "$RUST_BUNDLE" "$OUT/ZonusDevices.rust.clap"
        [[ -n "$ZFX_BUNDLE" ]] && cp -R "$ZFX_BUNDLE" "$OUT/ZonusZfx.clap"
        [[ -n "$ZFX_DYNACAB" ]] && cp "$ZFX_DYNACAB" "$OUT/"
        # Windows takes the icon from the executable itself (its build script).
        if [[ -n "$EXE" ]]; then
            RUN="\"$OUT/zonus$EXE\""
        else
        # The desktop's parts (freedesktop): the icon as a hicolor theme folder, drawn by the code
        # that draws the running app's window icon (`zonus icon`); a desktop entry whose Exec
        # install.sh fills in; and install.sh, which puts the folder where the desktop finds it.
        "$BINARY" icon "$OUT/icons"
        cat > "$OUT/zonus.desktop" <<'EOF'
[Desktop Entry]
Type=Application
Name=Zonus
GenericName=Digital Audio Workstation
Comment=Record, arrange and mix audio and MIDI
Exec=@EXEC@ %f
Icon=zonus
Terminal=false
Categories=AudioVideo;Audio;Midi;Recorder;
Keywords=DAW;audio;MIDI;recording;mixing;
StartupWMClass=zonus
EOF
        cp "$RS/scripts/install-linux.sh" "$OUT/install.sh"
        chmod +x "$OUT/install.sh"
        RUN="\"$OUT/zonus\"   (or \"$OUT/install.sh\" to add it to the desktop's menu)"
        fi ;;
esac

echo
echo "app: $OUT"
[[ -n "$RUST_BUNDLE" ]] || echo "     (no devices: every built-in device is a stand-in)"
echo "run: $RUN"
