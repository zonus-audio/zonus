#!/usr/bin/env bash
# ---------------------------------------------------------------------------
# Installs the Linux app folder `rs/scripts/build.sh` assembled (it ships this script beside the
# binary as install.sh) for one user, where the desktop finds it:
#
#   <prefix>/opt/zonus/                     the app, MCP bridge, device bundles and their data
#   <prefix>/bin/zonus                      a link to it, for a terminal
#   <prefix>/share/applications/zonus.desktop
#   <prefix>/share/icons/hicolor/...        the icon, as `zonus icon` drew it
#
#   usage: install.sh [--prefix DIR] [--uninstall]     (prefix default: ~/.local)
#
# Copied, not linked: a later build.sh run replaces its own folder and leaves this one working.
# ---------------------------------------------------------------------------
set -euo pipefail

HERE="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
PREFIX="${XDG_DATA_HOME:+$(dirname "$XDG_DATA_HOME")}"
PREFIX="${PREFIX:-$HOME/.local}"
UNINSTALL=0
while [[ $# -gt 0 ]]; do
    case "$1" in
        --prefix)    PREFIX="${2:?--prefix needs a directory}"; shift ;;
        --prefix=*)  PREFIX="${1#--prefix=}" ;;
        --uninstall) UNINSTALL=1 ;;
        -h|--help)   sed -n '3,15p' "$0"; exit 0 ;;
        *)           echo "error: unknown argument '$1'" >&2; exit 2 ;;
    esac
    shift
done

APP="$PREFIX/opt/zonus"
BIN="$PREFIX/bin/zonus"
DESKTOP="$PREFIX/share/applications/zonus.desktop"
ICONS="$PREFIX/share/icons/hicolor"

refresh() {
    command -v gtk-update-icon-cache >/dev/null 2>&1 && [[ -f "$ICONS/index.theme" ]] \
        && gtk-update-icon-cache -q -f -t "$ICONS" || true
    command -v update-desktop-database >/dev/null 2>&1 \
        && update-desktop-database -q "$PREFIX/share/applications" || true
    # KDE reads its own cache of desktop entries.
    for k in kbuildsycoca6 kbuildsycoca5; do
        if command -v "$k" >/dev/null 2>&1; then
            "$k" >/dev/null 2>&1 || true
            break
        fi
    done
}

if [[ $UNINSTALL -eq 1 ]]; then
    rm -rf "$APP"
    [[ -L "$BIN" ]] && rm -f "$BIN"
    rm -f "$DESKTOP"
    find "$ICONS" -path '*/apps/zonus.*' -delete 2>/dev/null || true
    refresh
    echo "removed Zonus from $PREFIX"
    exit 0
fi

[[ -x "$HERE/zonus" ]] || { echo "error: no zonus binary beside this script ($HERE)" >&2; exit 1; }

# The app and its device bundles, replaced whole.
rm -rf "$APP.new"
mkdir -p "$APP.new"
cp "$HERE/zonus" "$HERE/zonus-mcp" "$APP.new/"
cp "$HERE/THIRD-PARTY-NOTICES.txt" "$APP.new/"
cp -R "$HERE/licenses" "$APP.new/"
if [[ -e "$HERE/ZonusDevices.rust.clap" ]]; then
    cp -R "$HERE/ZonusDevices.rust.clap" "$APP.new/"
fi
if [[ -e "$HERE/ZonusZfx.clap" ]]; then
    cp -R "$HERE/ZonusZfx.clap" "$APP.new/"
    [[ ! -d "$HERE/Z-FX" ]] || cp -R "$HERE/Z-FX" "$APP.new/"
    [[ ! -f "$HERE/dyna_cabs_1p10.syx" ]] || cp "$HERE/dyna_cabs_1p10.syx" "$APP.new/"
fi
rm -rf "$APP"
mv "$APP.new" "$APP"

mkdir -p "$(dirname "$BIN")"
ln -sfn "$APP/zonus" "$BIN"

# The icon in every size `zonus icon` drew.
if [[ -d "$HERE/icons" ]]; then
    mkdir -p "$ICONS"
    cp -R "$HERE/icons/." "$ICONS/"
fi

# The desktop entry, pointing at the installed binary. StartupWMClass is the X11 class the app's
# windows carry, so the taskbar groups them under this entry and its icon.
mkdir -p "$(dirname "$DESKTOP")"
sed "s|@EXEC@|$APP/zonus|g" "$HERE/zonus.desktop" > "$DESKTOP"
chmod 644 "$DESKTOP"

refresh
echo "installed Zonus in $APP"
echo "menu:     $DESKTOP"
echo "terminal: $BIN"
