#!/usr/bin/env bash
# ---------------------------------------------------------------------------
# A plug-in bundle exports its entry point and nothing of ours.
#
# The app, the native bundle and the optional one are built from the same crates. If a bundle
# exported them, the dynamic loader could answer one image's call with another's copy (weak
# definitions on macOS, any exported symbol on Linux), and the two may be of different versions.
# Nothing in a build fails when that happens, so it is checked here.
#
# The check goes by name rather than by count: a library inside a bundle may register a few symbols
# of its own (Objective-C classes).
#
#   usage: scripts/check-plugin-exports.sh <path to the plugin's binary>
# ---------------------------------------------------------------------------
set -euo pipefail

BIN="${1:-}"
if [[ -z "$BIN" || ! -f "$BIN" ]]; then
    echo "usage: $0 <plugin binary>" >&2
    exit 2
fi

case "$(uname -s)" in
    Darwin) EXPORTS=$(nm -gU "$BIN") ;;
    Linux)  EXPORTS=$(nm -D --defined-only "$BIN") ;;
    *)
        # Windows exports only what is explicitly declared.
        echo "check-plugin-exports: not applicable on $(uname -s), skipping"
        exit 0
        ;;
esac

NAMES=$(printf '%s\n' "$EXPORTS" | awk 'NF { print $NF }')
TOTAL=$(printf '%s\n' "$NAMES" | grep -c . || true)
echo "check-plugin-exports: $(basename "$BIN") exports $TOTAL symbol(s)"

if ! printf '%s\n' "$NAMES" | grep -qE '^_?clap_entry$'; then
    echo "FAIL: clap_entry is not exported: no host can load this bundle" >&2
    exit 1
fi

LEAKED=$(printf '%s\n' "$NAMES" | grep -i 'zonus' || true)
if [[ -n "$LEAKED" ]]; then
    echo "FAIL: symbols of ours are exported, so another image could be bound to them:" >&2
    printf '%s\n' "$LEAKED" | head -20 >&2
    exit 1
fi

echo "check-plugin-exports: OK, nothing of ours is exported"
