#!/usr/bin/env python3
"""Verify all twelve §11.1 fuzz targets exist and build with nightly."""
from pathlib import Path
import os
import subprocess
import tomllib

ROOT = Path(__file__).resolve().parents[1]
SETS = {
    "fuzz/parsers/Cargo.toml": {
        "mime_magic", "uri", "thumbnail_png", "trashinfo", "search_query",
        "desktop", "exec", "views", "session",
    },
    "fuzz/archive/Cargo.toml": {"archive_zip", "archive_tar", "archive_7z"},
}
TARGETS = {
    "fuzz/parsers/Cargo.toml": "/var/tmp/dpfm/fuzz-parser-target",
    "fuzz/archive/Cargo.toml": "/var/tmp/dpfm/fuzz-archive-target",
}
all_names = set()
for manifest, expected in SETS.items():
    data = tomllib.loads((ROOT / manifest).read_text())
    names = {entry["name"] for entry in data.get("bin", [])}
    if expected - names:
        raise SystemExit(f"{manifest}: missing targets {sorted(expected - names)}")
    all_names |= expected
    env = {**os.environ, "CARGO_TARGET_DIR": os.environ.get("HICS_FUZZ_TARGET_DIR", TARGETS[manifest]),
           "CARGO_BUILD_JOBS": "1", "RUSTFLAGS": "-C debuginfo=0"}
    subprocess.run(
        ["cargo", "+nightly", "build", "--offline", "--locked", "--manifest-path", manifest, "--bins"],
        cwd=ROOT, env=env, check=True, timeout=1200, stdout=subprocess.PIPE,
    )
if len(all_names) != 12:
    raise SystemExit(f"expected 12 unique fuzz targets, got {len(all_names)}")
print(f"PASS fuzz targets {len(all_names)} build nightly: {', '.join(sorted(all_names))}")
