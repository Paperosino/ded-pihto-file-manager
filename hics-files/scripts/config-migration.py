#!/usr/bin/env python3
"""Capture and verify a profile migration between application MAJOR releases.

REQ-ENG-162 requires reading the configuration of the previous MAJOR release
through a migration verified on a real file. This helper makes that future
check reproducible:

* ``snapshot`` captures an existing XDG profile with application version, Git
  commit/tag and SHA-256 of every configuration file (provenance record);
* ``verify`` refuses a snapshot that is not from the immediately preceding MAJOR
  release, restores it into an isolated HOME, starts the current application
  against it and checks that diagnose and the places/bookmarks projection read
  the profile. The bookmark projection and original file bytes are compared.

It does not replace the GUI migration tests or the manual release checklist;
it records the checkout and executable hashes, not the origin of the input
profile. Only the bookmark projection is compared semantically.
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
    match = SEMVER.fullmatch(value) if isinstance(value, str) else None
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


def reported_version(app: Path, env: dict[str, str]) -> str | None:
    result = subprocess.run([str(app), "--diagnose"], capture_output=True, text=True,
                            timeout=30, env=env)
    versions = re.findall(r"^version: (.*)$", result.stdout, re.M)
    if result.returncode or len(versions) != 1 or not SEMVER.fullmatch(versions[0]):
        return None
    return versions[0]


def bookmark_projection(app: Path, env: dict[str, str], expected: int) -> str:
    # Let the product canonicalize URIs and merge bookmarks with system rows.
    result = subprocess.run([str(app), "--places", "--json"], capture_output=True,
                            text=True, timeout=30, env=env)
    if result.returncode:
        raise ValueError("application failed --places")
    entries = json.loads(result.stdout)
    if not isinstance(entries, list) or not all(isinstance(row, dict) for row in entries):
        raise ValueError("invalid places output")
    rows = []
    for row in entries:
        if not row.get("bookmarkId"):
            continue
        fields = (row["bookmarkId"], row["uri"], row["label"])
        if type(row.get("bookmarkIndex")) is not int or not all(
                isinstance(value, str) and value for value in fields):
            raise ValueError("invalid bookmarks projection")
        rows.append((row["bookmarkIndex"], *fields))
    rows.sort()
    if ([row[0] for row in rows] != list(range(expected))
            or len({row[1] for row in rows}) != expected):
        raise ValueError("bookmarks missing from places projection")
    return hashlib.sha256(json.dumps(rows).encode()).hexdigest()


def bookmark_count(profile: Path) -> int:
    path = profile / "bookmarks.toml"
    if not path.exists():
        return 0
    return len(tomllib.loads(path.read_text(encoding="utf-8")).get("bookmark", []))


def check_copy(config: Path, files: dict) -> None:
    for name, record in files.items():
        path = config / name
        if path.is_symlink() or not path.is_file() or digest(path) != record["sha256"]:
            raise ValueError(f"configuration file changed on read: {name}")


def snapshot(profile: Path, output: Path, app: Path) -> int:
    if output.exists():
        raise ValueError(f"output exists: {output}")
    if not profile.is_dir():
        raise ValueError(f"profile directory missing: {profile}")
    output.mkdir(mode=0o700, parents=True)
    target = output / "profile"
    target.mkdir()
    files = {}
    for name in FILES:
        source = profile / name
        if source.is_symlink() or (source.exists() and not source.is_file()):
            raise ValueError(f"unsupported profile entry: {name}")
        if source.is_file():
            shutil.copyfile(source, target / name)
            files[name] = {"sha256": digest(target / name),
                           "size": (target / name).stat().st_size}
    if not files:
        raise ValueError("profile has none of the expected configuration files")
    probe = output / "probe"
    env = isolated_env(probe)
    shutil.copytree(target, probe / "config/hics-fm")
    reported = reported_version(app, env)
    if not reported:
        raise ValueError("application --diagnose did not report a version")
    check_copy(probe / "config/hics-fm", files)
    projection = bookmark_projection(app, env, bookmark_count(target))
    check_copy(probe / "config/hics-fm", files)
    git = subprocess.run(["git", "-C", str(ROOT), "rev-parse", "HEAD"],
                         capture_output=True, text=True, check=True)
    tags = subprocess.run(["git", "-C", str(ROOT), "tag", "--points-at", git.stdout.strip()],
                          capture_output=True, text=True, check=True)
    manifest = {
        "schema": 2,
        "bookmarks_sha256": projection,
        "application_version": reported,
        "application_sha256": digest(app),
        "git_commit": git.stdout.strip(),
        "git_tags": [line for line in tags.stdout.splitlines() if line],
        "files": files,
    }
    (output / "manifest.json").write_text(
        json.dumps(manifest, ensure_ascii=False, indent=2) + "\n", encoding="utf-8")
    print(f"PASS config snapshot {len(files)} files version={reported}")
    return 0


def verify(snapshot_dir: Path, app: Path, output: Path, target: str | None = None) -> int:
    manifest = json.loads((snapshot_dir / "manifest.json").read_text(encoding="utf-8"))
    if not isinstance(manifest, dict):
        raise ValueError("invalid snapshot manifest")
    source = snapshot_dir / "profile"
    previous = manifest["application_version"]
    current = target or version()
    if major(previous) + 1 != major(current):
        raise ValueError(
            f"profile is from version {previous}; a previous MAJOR release is required "
            f"before {current} (this is the documented REQ-ENG-162 boundary)")
    files = manifest.get("files")
    if (manifest.get("schema") != 2 or not isinstance(files, dict) or not files
            or not set(files) <= set(FILES) or source.is_symlink() or not source.is_dir()
            or {path.name for path in source.iterdir()} != set(files)):
        raise ValueError("invalid snapshot file inventory or schema")
    for name, record in files.items():
        path = source / name
        if (not isinstance(record, dict) or path.is_symlink() or not path.is_file()
                or path.stat().st_size != record.get("size")
                or digest(path) != record.get("sha256")):
            raise ValueError(f"snapshot file changed or missing: {name}")
    output.mkdir(mode=0o700, parents=True)
    home = output / "home"
    env = isolated_env(home)
    config = home / "config/hics-fm"
    config.mkdir(parents=True)
    for name in files:
        shutil.copyfile(source / name, config / name)
    check_copy(config, files)
    if reported_version(app, env) != current:
        raise ValueError("current release failed --diagnose")
    check_copy(config, files)
    count = bookmark_count(source)
    if bookmark_projection(app, env, count) != manifest["bookmarks_sha256"]:
        raise ValueError("bookmarks changed in places projection")
    check_copy(config, files)
    report = {
        "previous_application_sha256": manifest["application_sha256"],
        "current_application_sha256": digest(app),
        "version_override": target is not None,
        "previous_version": previous, "current_version": current,
        "git_commit": manifest.get("git_commit"), "git_tags": manifest.get("git_tags"),
        "checks": {"diagnose": True, "places": True, "bookmarks": count,
                   "files_unchanged_on_read": True},
        "changed": [],
    }
    (output / "report.json").write_text(
        json.dumps(report, ensure_ascii=False, indent=2) + "\n", encoding="utf-8")
    mode = "version override" if target is not None else "workspace version"
    print(f"PASS config migration read ({mode}) {previous} -> {current} "
          f"bookmarks={count} unchanged=True")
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
