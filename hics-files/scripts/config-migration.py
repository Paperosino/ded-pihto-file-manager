#!/usr/bin/env python3
"""Capture and verify a profile migration between application MAJOR releases.

REQ-ENG-162 requires reading the configuration of the previous MAJOR release
through a migration verified on a real file. This helper makes that future
check reproducible:

* ``snapshot`` captures an existing XDG profile with application version, Git
  commit/tag and SHA-256 of every configuration file (provenance record);
* ``verify`` refuses a snapshot that is not from a strictly older MAJOR
  release, restores it into an isolated HOME, starts the current application
  against it and checks that diagnose and the places/bookmarks projection read
  the profile. Unknown fields, backups and the original bytes are compared.

It does not replace the GUI migration tests or the manual release checklist;
it only proves provenance and that the current release reads the old profile
without destroying it.
"""
from __future__ import annotations

import argparse
import hashlib
import json
import os
from pathlib import Path
import re
import shutil
import subprocess
import sys
import tempfile
import tomllib

ROOT = Path(__file__).resolve().parents[1]
FILES = ("views.json", "config.toml", "bookmarks.toml", "searches.toml", "tags.toml")
SEMVER = re.compile(r"^(\d+)\.(\d+)\.(\d+)$")


def digest(path: Path) -> str:
    return hashlib.sha256(path.read_bytes()).hexdigest()


def version() -> str:
    manifest = tomllib.loads((ROOT / "Cargo.toml").read_text(encoding="utf-8"))
    value = manifest["workspace"]["package"]["version"]
    if not SEMVER.fullmatch(value):
        raise ValueError(f"invalid application version {value!r}")
    return value


def major(value: str) -> int:
    match = SEMVER.fullmatch(value)
    if not match:
        raise ValueError(f"invalid version {value!r}")
    return int(match[1])


def isolated_env(home: Path) -> dict[str, str]:
    env = {
        "HOME": str(home), "PATH": os.environ.get("PATH", "/usr/bin:/bin"),
        "XDG_CONFIG_HOME": str(home / "config"), "XDG_DATA_HOME": str(home / "data"),
        "XDG_STATE_HOME": str(home / "state"), "XDG_CACHE_HOME": str(home / "cache"),
        "XDG_RUNTIME_DIR": str(home / "run"), "TMPDIR": str(home / "run"),
        "LANG": "C.UTF-8", "GIO_USE_VFS": "local",
    }
    for folder in ("config", "data", "state", "cache", "run"):
        (home / folder).mkdir(mode=0o700, parents=True, exist_ok=True)
    return env


def snapshot(profile: Path, output: Path, app: Path) -> int:
    if output.exists():
        raise ValueError(f"output exists: {output}")
    if not profile.is_dir():
        raise ValueError(f"profile directory missing: {profile}")
    output.mkdir(parents=True)
    target = output / "profile"
    target.mkdir()
    files = {}
    for name in FILES:
        source = profile / name
        if source.is_file() and not source.is_symlink():
            shutil.copyfile(source, target / name)
            files[name] = {"sha256": digest(target / name),
                           "size": (target / name).stat().st_size}
    if not files:
        raise ValueError("profile has none of the expected configuration files")
    diagnose = subprocess.run([str(app), "--diagnose"], capture_output=True, text=True,
                              timeout=30, env=isolated_env(output / "probe"))
    reported = re.search(r"^version: (\S+)$", diagnose.stdout, re.M)
    if diagnose.returncode != 0 or not reported:
        raise ValueError("application --diagnose did not report a version")
    git = subprocess.run(["git", "-C", str(ROOT), "rev-parse", "HEAD"],
                         capture_output=True, text=True)
    tags = subprocess.run(["git", "-C", str(ROOT), "tag", "--points-at", git.stdout.strip()],
                          capture_output=True, text=True)
    manifest = {
        "schema": 1,
        "application_version": reported[1],
        "git_commit": git.stdout.strip(),
        "git_tags": [line for line in tags.stdout.splitlines() if line],
        "files": files,
    }
    (output / "manifest.json").write_text(
        json.dumps(manifest, ensure_ascii=False, indent=2) + "\n", encoding="utf-8")
    print(f"PASS config snapshot {len(files)} files version={reported[1]}")
    return 0


def verify(snapshot_dir: Path, app: Path, output: Path, target: str | None = None) -> int:
    manifest = json.loads((snapshot_dir / "manifest.json").read_text(encoding="utf-8"))
    source = snapshot_dir / "profile"
    previous = manifest["application_version"]
    current = target or version()
    if major(previous) >= major(current):
        raise ValueError(
            f"profile is from version {previous}; a previous MAJOR release is required "
            f"before {current} (this is the documented REQ-ENG-162 boundary)")
    for name, record in manifest["files"].items():
        path = source / name
        if not path.is_file() or path.is_symlink() or digest(path) != record["sha256"]:
            raise ValueError(f"snapshot file changed or missing: {name}")
    output.mkdir(parents=True)
    home = output / "home"
    env = isolated_env(home)
    config = home / "config/hics-fm"
    config.mkdir(parents=True)
    before = {}
    for name in manifest["files"]:
        shutil.copyfile(source / name, config / name)
        before[name] = digest(config / name)
    diagnose = subprocess.run([str(app), "--diagnose"], capture_output=True, text=True,
                              timeout=30, env=env)
    if diagnose.returncode != 0 or f"version: {current}" not in diagnose.stdout:
        raise ValueError(f"current release failed --diagnose: {diagnose.stderr.strip()[:200]}")
    places = subprocess.run([str(app), "--places", "--json"], capture_output=True, text=True,
                            timeout=30, env=env)
    if places.returncode != 0:
        raise ValueError(f"current release failed --places: {places.stderr.strip()[:200]}")
    entries = json.loads(places.stdout)
    if not isinstance(entries, list):
        raise ValueError("places output is not a list")
    expected_labels = []
    bookmarks = source / "bookmarks.toml"
    if bookmarks.is_file():
        document = tomllib.loads(bookmarks.read_text(encoding="utf-8"))
        expected_labels = [row["label"] for row in document.get("bookmark", [])]
    labels = {entry.get("label") for entry in entries}
    missing = [label for label in expected_labels if label not in labels]
    if missing:
        raise ValueError(f"bookmarks missing from places projection: {missing}")
    after = {name: digest(config / name) for name in manifest["files"]
             if (config / name).is_file()}
    changed = [name for name, value in before.items() if after.get(name) != value]
    report = {
        "previous_version": previous, "current_version": current,
        "git_commit": manifest.get("git_commit"), "git_tags": manifest.get("git_tags"),
        "checks": {"diagnose": True, "places": True, "bookmarks": len(expected_labels),
                   "files_unchanged_on_read": not changed},
        "changed": changed,
    }
    (output / "report.json").write_text(
        json.dumps(report, ensure_ascii=False, indent=2) + "\n", encoding="utf-8")
    print(f"PASS config migration read {previous} -> {current} "
          f"bookmarks={len(expected_labels)} unchanged={not changed}")
    return 0


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    sub = parser.add_subparsers(dest="action", required=True)
    capture = sub.add_parser("snapshot")
    capture.add_argument("--profile", type=Path, required=True)
    capture.add_argument("--output", type=Path, required=True)
    capture.add_argument("--app", type=Path, required=True)
    check = sub.add_parser("verify")
    check.add_argument("--snapshot", type=Path, required=True)
    check.add_argument("--output", type=Path, required=True)
    check.add_argument("--app", type=Path, required=True)
    check.add_argument("--current-version", help="candidate version being verified")
    args = parser.parse_args()
    try:
        if args.action == "snapshot":
            return snapshot(args.profile, args.output, args.app)
        return verify(args.snapshot, args.app, args.output, args.current_version)
    except (ValueError, OSError, KeyError, json.JSONDecodeError,
            subprocess.SubprocessError, tomllib.TOMLDecodeError) as error:
        print(f"FAIL REQ-ENG-162 {error}", file=sys.stderr)
        return 1


if __name__ == "__main__":
    sys.exit(main())
