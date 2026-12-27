#!/usr/bin/env bash
# ---------------------------------------------------------------------------
# Packs what `rs/scripts/build.sh` put into rs/target/dist/release as the file people download:
#
#   Zonus-<version>-macOS-arm64.dmg       Zonus.app beside a link to Applications
#   Zonus-<version>-Windows-x64.zip       the folder Zonus-<version>
#   Zonus-<version>-Linux-x64.tar.gz      the folder Zonus-<version>, with install.sh
#
#   usage: pack-release.sh OUT_DIR
#
# The version is the one of rs/Cargo.toml. The site recognises the system by these names.
# ---------------------------------------------------------------------------
set -euo pipefail

RS="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
[[ $# -eq 1 ]] || { sed -n '3,12p' "$0" >&2; exit 2; }
mkdir -p "$1"
OUT="$(cd "$1" && pwd)"
DIST="$RS/target/dist/release"

VERSION="$(sed -n 's/^version *= *"\(.*\)"/\1/p' "$RS/Cargo.toml" | head -1)"
[[ -n "$VERSION" ]] || { echo "error: no version in $RS/Cargo.toml" >&2; exit 1; }
case "$(uname -m)" in
    arm64|aarch64) ARCH="arm64" ;;
    x86_64|amd64)  ARCH="x64" ;;
    *) echo "error: no name for the processor $(uname -m)" >&2; exit 1 ;;
esac
case "$(uname -s)" in
    Darwin)               SYSTEM="macOS";   APP="$DIST/Zonus.app"; EXT="dmg" ;;
    MINGW*|MSYS*|CYGWIN*) SYSTEM="Windows"; APP="$DIST/zonus";     EXT="zip" ;;
    *)                    SYSTEM="Linux";   APP="$DIST/zonus";     EXT="tar.gz" ;;
esac
[[ -d "$APP" ]] || { echo "error: no $APP; run rs/scripts/build.sh first" >&2; exit 1; }

# A local build may carry the separate Z-FX package and a cabinet library. Neither is ours to release here.
private="$(find "$APP" \( -iname '*zfx*' -o -iname 'z-fx' -o -iname '*.syx' \) -print)"
[[ -z "$private" ]] || { echo "error: not for a release; build with --no-zfx:" >&2; echo "$private" >&2; exit 1; }
[[ -e "$APP/ZonusDevices.rust.clap" || -e "$APP/Contents/PlugIns/ZonusDevices.rust.clap" ]] \
    || { echo "error: $APP has no devices" >&2; exit 1; }

FILE="$OUT/Zonus-$VERSION-$SYSTEM-$ARCH.$EXT"
STAGE="$(mktemp -d "${TMPDIR:-/tmp}/zonus-release.XXXXXX")"
trap 'rm -rf "$STAGE"' EXIT
chmod 755 "$STAGE" # mktemp closes it to others, and the disk image would keep that
rm -f "$FILE"
case "$SYSTEM" in
    macOS)
        ditto "$APP" "$STAGE/Zonus.app"
        codesign --verify --deep --strict "$STAGE/Zonus.app"
        ln -s /Applications "$STAGE/Applications"
        # hdiutil sometimes finds its own volume busy, most often on a build server.
        for attempt in 1 2 3; do
            hdiutil create -quiet -ov -format UDZO -fs HFS+ -volname "Zonus $VERSION" \
                -srcfolder "$STAGE" "$FILE" && break
            [[ $attempt -lt 3 ]] || { echo "error: hdiutil made no image" >&2; exit 1; }
            sleep 5
        done
        hdiutil verify -quiet "$FILE" ;;
    Windows)
        cp -R "$APP" "$STAGE/Zonus-$VERSION"
        # Git Bash has no zip.
        (cd "$STAGE" && python3 -c 'import shutil, sys; shutil.make_archive("package", "zip", ".", sys.argv[1])' "Zonus-$VERSION")
        mv "$STAGE/package.zip" "$FILE" ;;
    Linux)
        cp -a "$APP" "$STAGE/Zonus-$VERSION"
        tar --owner=0 --group=0 --numeric-owner -czf "$FILE" -C "$STAGE" "Zonus-$VERSION" ;;
esac
echo "$FILE"
