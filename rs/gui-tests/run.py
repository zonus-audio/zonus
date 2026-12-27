#!/usr/bin/env python3
"""The GUI tests over the real Zonus app. Run on request only: never by cargo test, never in CI.

    rs/scripts/gui-tests.sh                      every suite (the slow tests left out)
    rs/scripts/gui-tests.sh mixer tracks         two suites
    rs/scripts/gui-tests.sh mixer.mute_on_strip  one test
    rs/scripts/gui-tests.sh 'clips.*fade*'       a glob over suite.test
    rs/scripts/gui-tests.sh -k undo              ids containing "undo"
    rs/scripts/gui-tests.sh --list               what there is, without running it
    rs/scripts/gui-tests.sh --coverage           the parity checklist's rows and their tests

The app moves the real pointer and types real keys: leave the mouse and the keyboard alone while it
runs, and keep the screen unlocked. See rs/gui-tests/README.md.
"""

import argparse
import os
import re
import sys
import time

sys.dont_write_bytecode = True
ROOT = os.path.dirname(os.path.abspath(__file__))
RS = os.path.dirname(ROOT)
sys.path.insert(0, ROOT)

from harness import runner  # noqa: E402

DEFAULT_APP = os.path.join(RS, "target", "dist", "release", "Zonus.app", "Contents", "MacOS", "zonus")
PARITY = os.path.join(os.path.dirname(RS), "docs", "rust-parity.md")


def parity_rows():
    """(section, feature, Rust status) for every row of the checklist's tables."""
    rows, section = [], ""
    with open(PARITY, encoding="utf-8") as f:
        for line in f:
            if line.startswith("## "):
                section = line[3:].strip()
            m = re.match(r"\|\s*([^|]+?)\s*\|\s*([^|]*?)\s*\|\s*([^|]*?)\s*\|", line)
            if m and m.group(1) not in ("feature", "---") and not set(m.group(1)) <= set("-: "):
                rows.append((section, m.group(1), m.group(3)))
    return rows


def coverage(tests):
    if not os.path.exists(PARITY):
        print("no feature list (docs/rust-parity.md): it is not part of the public repository")
        return 1
    by_row = {}
    for t in tests:
        for c in t.covers:
            by_row.setdefault(c, []).append(t.id)
    known = set()
    section = None
    for sec, feature, rust in parity_rows():
        if sec != section:
            section = sec
            print(f"\n{sec}")
        known.add(feature)
        ids = by_row.get(feature, [])
        mark = f"{len(ids):2d} test(s)" if ids else "   --     "
        print(f"  {rust or '  '}  {mark}  {feature}")
    unknown = sorted(set(by_row) - known)
    if unknown:
        print("\ncovers= names no row of docs/rust-parity.md has:")
        for u in unknown:
            print(f"  {u}: {', '.join(by_row[u])}")
        return 1
    return 0


def main():
    p = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    p.add_argument("selectors", nargs="*", help="suite, suite.test or a glob over suite.test")
    p.add_argument("-k", dest="keyword", help="only ids containing this")
    p.add_argument("--list", action="store_true", help="list the chosen tests and exit")
    p.add_argument("--coverage", action="store_true", help="the parity rows and their tests")
    p.add_argument("--slow", action="store_true", help="include the slow tests")
    p.add_argument("--app", default=os.environ.get("ZONUS_GUI_TEST_APP", DEFAULT_APP), help="the zonus binary")
    p.add_argument("--out", help="where failures are written (default rs/target/gui-tests/<time>)")
    p.add_argument("-x", "--failfast", action="store_true", help="stop at the first failure")
    p.add_argument("--countdown", type=int, default=3, help="seconds to take your hands off first")
    a = p.parse_args()

    tests = runner.discover()
    if a.coverage:
        return coverage(tests)
    chosen = runner.select(tests, a.selectors, a.keyword, a.slow)
    if a.list:
        for t in chosen:
            flags = " (slow)" if t.slow else ""
            print(f"{t.id}{flags}  {t.doc}")
        print(f"{len(chosen)} of {len(tests)} test(s)")
        return 0
    if not chosen:
        print(f"nothing matches {a.selectors} {a.keyword or ''}; --list shows what there is")
        return 2
    problems = runner.preflight(a.app)
    if problems:
        for pr in problems:
            print("cannot run:", pr)
        return 2
    out = os.path.abspath(a.out) if a.out else os.path.join(RS, "target", "gui-tests", time.strftime("%Y%m%d-%H%M%S"))
    os.makedirs(out, exist_ok=True)
    print(f"{len(chosen)} test(s) against {a.app}\noutput: {out}")
    for i in range(a.countdown, 0, -1):
        print(f"  hands off the mouse and keyboard: {i}", flush=True)
        time.sleep(1)

    results = []
    began = time.monotonic()
    for t in chosen:
        status, detail, took = runner.run_one(t, a.app, out)
        results.append((t, status, detail))
        print(f"{status:5s} [{took:5.1f} s] {t.id}", flush=True)
        if status in ("FAIL", "ERROR"):
            for line in detail.strip().splitlines():
                print(f"        {line}")
            print(f"        -> {os.path.join(out, t.suite, t.name)}")
            if a.failfast:
                break
        elif status == "SKIP":
            print(f"        {detail}")
    counts = {s: sum(1 for _, st, _ in results if st == s) for s in ("PASS", "FAIL", "ERROR", "SKIP")}
    print(f"\n{counts['PASS']} passed, {counts['FAIL']} failed, {counts['ERROR']} errors, "
          f"{counts['SKIP']} skipped in {time.monotonic() - began:.0f} s")
    bad = [t.id for t, s, _ in results if s in ("FAIL", "ERROR")]
    if bad:
        print("failed:\n  " + "\n  ".join(bad))
        print("again: rs/scripts/gui-tests.sh " + " ".join(bad))
    return 1 if bad else 0


if __name__ == "__main__":
    sys.exit(main())
