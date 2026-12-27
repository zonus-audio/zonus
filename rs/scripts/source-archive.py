#!/usr/bin/env python3
"""Stage the open Zonus source with the five pinned library trees."""

import argparse
import io
import json
from pathlib import Path, PurePosixPath
import re
import shutil
import subprocess
import tarfile
import tempfile
import tomllib

ROOT = Path(__file__).resolve().parents[2]

FILES = {
    "LICENSE",
    "rs/Cargo.toml",
    "rs/Cargo.lock",
    "rs/deny.toml",
    "rs/rust-toolchain.toml",
    "rs/tools/oracle/Cargo.toml",
    "rs/tools/oracle/rpp/comps-envelopes.RPP",
    "rs/tools/oracle/rpp/reaper-import-session.RPP",
    "rs/tools/oracle/rpp/session-import.RPP",
    "rs/crates/zonus/tests/data/package-split/native.wav",
    "devices/crates/zonus-devices/tests/data/irplayer/cab-mono-48k-16bit.wav",
    "devices/crates/zonus-devices/tests/data/irplayer/hall-mono-8k-8bit.wav",
    "devices/crates/zonus-devices/tests/data/irplayer/plate-mono-44k1-float.wav",
    "devices/crates/zonus-devices/tests/data/irplayer/room-stereo-48k-24bit.wav",
    "devices/crates/zonus-devices/tests/data/irplayer/spring-stereo-96k.aiff",
    "rs/scripts/build.sh",
    "rs/scripts/install-linux.sh",
    "rs/scripts/pack-release.sh",
    "rs/scripts/package-notices.py",
    "devices/README.md",
    "devices/Cargo.toml",
    "devices/Cargo.lock",
    "devices/deny.toml",
    "devices/rust-toolchain.toml",
    "devices/LICENSE",
    "devices/scripts/build-rust-bundle.sh",
    "devices/scripts/check-plugin-exports.sh",
    "devices/scripts/make-fmsix-bank.py",
    "devices/scripts/fmsix-outputs.json",
}
TREES = (
    "rs/crates/",
    "rs/tools/checks/",
    "rs/tools/oracle/src/",
    "rs/vendor/",
    "resources/icons/lucide/",
    "resources/icons/zonus/",
    "resources/logos/asio/",
    "devices/crates/zonus-arp/",
    "devices/crates/zonus-device-ui/",
    "devices/crates/zonus-devices/",
    "devices/crates/zonus-fx/",
    "devices/crates/zonus-stretch/",
)


def git(*args: str, root: Path = ROOT) -> bytes:
    return subprocess.check_output(["git", "-C", str(root), *args])


def preset_files() -> set[str]:
    names = {"fmsix-seed.json"}
    for path in (ROOT / "devices/crates/zonus-devices/src").rglob("*.rs"):
        names.update(re.findall(r'resources/presets/([\w.-]+\.json)"', path.read_text()))
    return {f"devices/resources/presets/{name}" for name in names}


def verify_preset(path: Path) -> None:
    document = json.loads(path.read_text())
    if path.name == "tags.json":
        if not document.keys() <= {"_comment", "groups"}:
            raise ValueError(f"{path.name}: unexpected top-level field")
        return
    if not document.keys() <= {"device", "_comment", "presets"}:
        raise ValueError(f"{path.name}: unexpected top-level field")
    for preset in document["presets"]:
        if not preset.keys() <= {"name", "tags", "params"}:
            raise ValueError(f"{path.name}: unexpected preset field")
        if not all(type(value) in (float, int, bool) for value in preset["params"].values()):
            raise ValueError(f"{path.name}: non-scalar preset parameter")


def source_files() -> set[str]:
    presets = preset_files()
    # The reviewed fallback notices are part of the build inputs, including
    # when qualifying an archive from an uncommitted packaging change.
    notices = json.loads((ROOT / "rs/licenses/registry-overrides.json").read_text())
    paths = FILES | presets | {"rs/licenses/registry-overrides.json"}
    paths.update(f"rs/licenses/{name}" for name in notices["sources"])
    for path in git("ls-files", "-z", "--cached").decode().split("\0"):
        if not path.startswith(TREES) or not (ROOT / path).is_file():
            continue
        if PurePosixPath(path).suffix.lower() in {".wav", ".aiff", ".aif", ".flac", ".mp3", ".zip", ".rpp"}:
            if path not in FILES:
                raise ValueError(f"unreviewed fixture {path}")
        paths.add(path)
    for path in presets:
        verify_preset(ROOT / path)
    return paths


def excluded_member(path: PurePosixPath) -> bool:
    return (
        {".git", ".env", ".ssh"}.intersection(path.parts)
        or any(part.lower().endswith(".zproj") for part in path.parts)
        or path.suffix.lower() in {".syx", ".clap"}
        or path.name in {"project.json", "project.history.json"}
    )


def stage_libraries(destination: Path) -> None:
    pins = tomllib.loads((ROOT / "rs/libs.toml").read_text())
    lines = []
    for name, spec in sorted(pins.items()):
        source = ROOT / "rs/.deps" / name
        tag = spec["tag"]
        rev = git("rev-parse", f"{tag}^{{commit}}", root=source).decode().strip()
        if rev != spec["rev"]:
            raise ValueError(f"{name}: {tag} resolves to {rev}, expected {spec['rev']}")
        target = destination / "rs/.deps" / name
        target.mkdir(parents=True)
        with tarfile.open(fileobj=io.BytesIO(git("archive", rev, root=source))) as archive:
            for member in archive.getmembers():
                if excluded_member(PurePosixPath(member.name)):
                    raise ValueError(f"{name}: unsupported archive member {member.name}")
            archive.extractall(target, filter="data")
        lines.append(f"[{name}]\ntag = {json.dumps(tag)}\nrev = {json.dumps(rev)}\n")
    (destination / "rs/libs.toml").write_text("\n".join(lines))
    device_deps = destination / "devices/.deps"
    device_deps.mkdir()
    for name in ("zonus-device-sdk", "zonus-ui"):
        (device_deps / name).symlink_to(f"../../rs/.deps/{name}", target_is_directory=True)


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("archive", type=Path, help="output .tar.gz path")
    args = parser.parse_args()
    output = args.archive.resolve()
    with tempfile.TemporaryDirectory(prefix="zonus-source-") as temporary:
        destination = Path(temporary) / "zonus-source"
        for path in sorted(source_files()):
            source = ROOT / path
            if source.is_symlink() or excluded_member(PurePosixPath(path)):
                raise ValueError(f"unsupported source archive member {path}")
            target = destination / path
            target.parent.mkdir(parents=True, exist_ok=True)
            shutil.copy2(source, target)
        shutil.copy2(ROOT / "docs/source-archive-build.md", destination / "README.md")
        stage_libraries(destination)
        with tempfile.NamedTemporaryFile(dir=output.parent, delete=False) as pending:
            temporary_output = Path(pending.name)
        try:
            with tarfile.open(temporary_output, "w:gz") as archive:
                archive.add(destination, arcname=destination.name)
            temporary_output.replace(output)
        finally:
            temporary_output.unlink(missing_ok=True)
    print(output)


if __name__ == "__main__":
    main()
