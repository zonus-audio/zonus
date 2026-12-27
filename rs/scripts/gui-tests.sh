#!/bin/sh
# The GUI tests over the real app (rs/gui-tests), on request only: never from cargo test or CI.
#
#   scripts/gui-tests.sh [--build] [run.py's arguments]
#
# --build first builds the app as scripts/build.sh does (release, with the devices). Without it
# the tests run the app already in target/dist/release (or --app PATH). macOS only for now: the
# tests drive the app through the Accessibility API and synthetic input, so the terminal needs the
# Accessibility permission, the screen must be unlocked, and the mouse and keyboard left alone.
set -eu
cd "$(dirname "$0")/.."
if [ "${1:-}" = "--build" ]; then
    shift
    scripts/build.sh
fi
exec python3 gui-tests/run.py "$@"
