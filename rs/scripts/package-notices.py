#!/usr/bin/env python3
"""Stage license texts and a component index from successful Cargo builds."""

import argparse
from collections import defaultdict
import json
from pathlib import Path
import re
import shutil
import sys
import tomllib

ROOT = Path(__file__).resolve().parents[2]
UPSTREAM = ROOT / "rs/licenses"
INDEX = "THIRD-PARTY-NOTICES.txt"
NOTICE_NAME = re.compile(r"^(licen[sc]es?|copying|notices?|copyright|unlicense)([-_. ]|$)", re.I)


def read_toml(path):
    return tomllib.loads(path.read_text(encoding="utf-8"))


def package_info(manifest):
    document = read_toml(manifest)
    package = document["package"]
    directory = manifest.parent
    inherited = {
        key for key in ("version", "license", "license-file")
        if package.get(key) == {"workspace": True}
    }
    workspace = None
    if inherited:
        if "workspace" in package:
            candidates = [directory / package["workspace"]]
        else:
            candidates = [directory, *directory.parents]
        for candidate in candidates:
            candidate_manifest = candidate / "Cargo.toml"
            if candidate_manifest.is_file():
                workspace_info = read_toml(candidate_manifest).get("workspace")
                if workspace_info is not None:
                    workspace = candidate
                    for key in inherited:
                        package[key] = workspace_info["package"][key]
                    break
        if workspace is None:
            raise ValueError(f"{manifest}: workspace metadata not found")
    return package, workspace, workspace if "license-file" in inherited else directory


def build_manifests(log):
    manifests = set()
    for line in log.read_text(encoding="utf-8").splitlines():
        if not line.startswith("{"):
            continue
        message = json.loads(line)
        if message["reason"] == "compiler-artifact":
            manifests.add(Path(message["manifest_path"]).resolve())
        elif message["reason"] == "build-finished" and message["success"] and manifests:
            return manifests
    raise ValueError(f"{log}: missing artifacts or successful build result")


def notice_files(directory):
    files = set()
    for path in directory.iterdir():
        if NOTICE_NAME.match(path.name):
            if path.is_file():
                files.add(path)
            elif path.is_dir():
                files.update(entry for entry in path.rglob("*") if entry.is_file())
    return files


def copy_notice(source, destination):
    if not source.is_file() or source.stat().st_size == 0:
        raise ValueError(f"missing or empty notice: {source}")
    destination.parent.mkdir(parents=True, exist_ok=True)
    shutil.copyfile(source, destination)


def embedded_notice(source, destination, comment_count):
    comments = re.findall(rb"/\*.*?\*/", source.read_bytes(), re.S)[:comment_count]
    if len(comments) != comment_count or not any(b"Copyright" in entry for entry in comments):
        raise ValueError(f"{source}: expected license comments not found")
    destination.parent.mkdir(parents=True, exist_ok=True)
    destination.write_bytes(b"\n\n".join(comments) + b"\n")


def asset_notices(with_devices):
    """Notice sources for embedded assets and vendored code outside Cargo's crate metadata."""
    deps = ROOT / "rs/.deps"
    host = deps / "zonus-plugin-host/crates"
    rubberband = deps / "zonus-media/third_party/rubberband-4.0.0"
    assets = {
        "Lucide icons": [ROOT / "resources/icons/lucide/LICENSE"],
        "Inter and Noto Sans Symbols 2 fonts": [
            deps / f"zonus-ui/crates/zonus-ui/fonts/{name}-LICENSE.txt"
            for name in ("Inter", "NotoSansSymbols2")
        ],
        "CLAP headers": [deps / "zonus-device-sdk/crates/zonus-clap-sys/include/clap/LICENSE"],
        "Rubber Band, KissFFT and Speex": [
            rubberband / relative for relative in (
                "COPYING", "VENDORED.md", "src/ext/kissfft/COPYING", "src/ext/speex/COPYING",
            )
        ],
        "LV2 host libraries": [
            host / f"zonus-lv2-sys/vendor/{name}/COPYING"
            for name in ("zix", "serd", "sord", "sratom", "lilv", "suil", "lv2")
        ],
    }
    if sys.platform == "darwin":
        assets["ysfx, EEL2, Cockos WDL, stb and dr_libs"] = [
            host / "zonus-ysfx-sys/ysfx" / relative for relative in (
                "LICENSE", "sources/eel2-gas/LICENSE.txt", "thirdparty/WDL/LICENSE.txt",
                "thirdparty/stb/LICENSE", "thirdparty/dr_libs/LICENSE",
            )
        ]
    if sys.platform == "win32":
        asio = deps / "zonus-io/crates/zonus-audio-io/third_party/asio"
        assets["Steinberg ASIO SDK headers, used under the GPLv3"] = [
            asio / "LICENSE.txt", asio / "README.md",
            ROOT / "resources/logos/asio/README.md",
        ]
    if with_devices:
        assets["Signalsmith Stretch and Linear"] = [
            ROOT / "devices/crates/zonus-stretch/LICENSE-signalsmith.txt"
        ]
    return assets


def source_notices():
    deps = ROOT / "rs/.deps"
    pommier = deps / "zonus-media/third_party/rubberband-4.0.0/src/ext/pommier"
    notices = {pommier / "neon_mathfun.h": 2, pommier / "sse_mathfun.h": 2}
    if sys.platform == "darwin":
        wdl = deps / "zonus-plugin-host/crates/zonus-ysfx-sys/ysfx/thirdparty/WDL/source/WDL"
        notices.update({
            wdl / "fft.c": 1,
            wdl / "eel2/nseel-compiler.c": 1,
            wdl / "eel2/y.tab.c": 3,
            wdl / "lice/lice.h": 1,
            wdl / "swell/swell.h": 1,
        })
    return notices


def embedded_destination(source):
    relative = source.relative_to(ROOT)
    if relative.parts[:2] == ("rs", ".deps"):
        relative = Path(*relative.parts[2:])
    return Path("licenses/embedded") / relative


def stage_notices(output, rust_notices, builds, cargo_only=False):
    overrides = json.loads((UPSTREAM / "registry-overrides.json").read_text(encoding="utf-8"))
    packages = defaultdict(set)
    for artifact, log in builds:
        for path in build_manifests(Path(log)):
            packages[path].add(artifact)

    lines = [
        "Zonus third-party notices",
        "",
        "Cargo components recorded in the packaged builds",
        "This inventory includes build dependencies and proc macros.",
        "",
    ]
    used_overrides = set()
    crate_ids = set()
    for manifest, artifacts in sorted(packages.items(), key=lambda entry: (entry[0].parent.name, entry[0])):
        package, workspace, license_base = package_info(manifest)
        crate = f"{package['name']}-{package['version']}"
        if crate in crate_ids:
            raise ValueError(f"multiple sources for {crate}: {manifest}")
        crate_ids.add(crate)
        directory = manifest.parent
        sources = {path: path.relative_to(directory) for path in notice_files(directory)}
        if workspace == ROOT / "rs":
            sources[ROOT / "LICENSE"] = Path("workspace/LICENSE")
        elif workspace is not None and workspace != directory:
            sources.update({
                path: Path("workspace") / path.relative_to(workspace)
                for path in notice_files(workspace)
            })
        if "license-file" in package:
            path = license_base / package["license-file"]
            sources.setdefault(path, Path(path.name))
        for name in overrides["packages"].get(crate, ()):
            sources[UPSTREAM / name] = Path("upstream") / name
            used_overrides.add(name)
        if not sources or not (package.get("license") or package.get("license-file")):
            raise ValueError(f"{crate}: missing license information in {manifest}")
        lines.append(f"{crate} | {package.get('license', 'See license file')} | {', '.join(sorted(artifacts))}")
        for source, relative in sorted(sources.items(), key=lambda item: item[1]):
            destination = Path("licenses/cargo") / crate / relative
            copy_notice(source, output / destination)
            lines.append(f"  {destination.as_posix()}")

    if not cargo_only:
        lines.extend(["", "Embedded assets and vendored components", ""])
        with_devices = any(artifact == "ZonusDevices.rust.clap" for artifact, _ in builds)
        for component, sources in asset_notices(with_devices).items():
            lines.append(component)
            for source in sources:
                destination = embedded_destination(source)
                copy_notice(source, output / destination)
                lines.append(f"  {destination.as_posix()}")

        lines.append("Notices from native source headers")
        for source, count in source_notices().items():
            destination = embedded_destination(source).with_suffix(".NOTICE.txt")
            embedded_notice(source, output / destination, count)
            lines.append(f"  {destination.as_posix()}")

    rust_destination = Path("licenses/rust/COPYRIGHT-library.html")
    copy_notice(rust_notices, output / rust_destination)
    lines.extend(["Rust standard library", f"  {rust_destination.as_posix()}"])
    if used_overrides:
        lines.extend(["", "Upstream sources for notices missing from published crates", ""])
        for name in sorted(used_overrides):
            lines.append(f"{name} | {overrides['sources'][name]}")
    (output / INDEX).write_text("\n".join(lines) + "\n", encoding="utf-8")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("output", type=Path)
    parser.add_argument("rust_notices", type=Path)
    parser.add_argument("--build", nargs=2, metavar=("ARTIFACT", "CARGO_LOG"), action="append", required=True)
    parser.add_argument("--cargo-only", action="store_true", help="omit application-specific embedded assets")
    args = parser.parse_args()
    stage_notices(args.output, args.rust_notices, args.build, args.cargo_only)


if __name__ == "__main__":
    main()
