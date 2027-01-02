#!/usr/bin/env python3
"""Replay documented F-07 seeds separately from the product workspace."""
from pathlib import Path
import os
import re
import subprocess

ROOT = Path(__file__).resolve().parents[1]
CORPUS = ROOT / "fuzz/corpus"


def seeds(directory):
    sources = (directory / "README.md").read_text()
    declared = re.findall(r"^\| `([^`]+)` \| [^|]+ \|$", sources, re.M)
    actual = sorted(p.relative_to(directory).as_posix() for p in directory.rglob("*")
                    if p.is_file() and p != directory / "README.md")
    if not actual or sorted(declared) != actual:
        raise ValueError(f"untracked or missing seeds: expected {declared}, found {actual}")
    rows = []
    for name in actual:
        path = directory / name
        if path.is_symlink() or path.stat().st_size > 507 or not name.startswith("uri/"):
            raise ValueError(f"unexpected corpus entry {name}")
        row = path.read_bytes()
        if not re.fullmatch(rb"(?:[\da-f]{2}){1,253}\n", row):
            raise ValueError(f"expected one hex seed in {name}")
        rows.append(row)
    return b"".join(rows)


def replay(command, data, timeout=60):
    try:
        subprocess.run(command, input=data, timeout=timeout, check=True, cwd=ROOT)
    except subprocess.TimeoutExpired as error:
        raise RuntimeError(f"F-07 failed: timeout after {timeout}s") from error


if __name__ == "__main__":
    target = Path(os.environ.get("CARGO_TARGET_DIR", ROOT / "target")).resolve()
    subprocess.run(["cargo", "build", "--locked", "--offline", "--manifest-path",
                    "fuzz/Cargo.toml", "--target-dir", str(target)], cwd=ROOT, check=True)
    replay([target / "debug/hics-uri-properties"], seeds(CORPUS))
    profile = ["cargo", "test", "--locked", "--offline", "--manifest-path",
               "fuzz/Cargo.toml", "--target-dir", str(target), "--test", "tab_profile"]
    subprocess.run([*profile, "--no-run"], cwd=ROOT, check=True)
    results = subprocess.run(profile, cwd=ROOT, timeout=60, check=True,
                             text=True, stdout=subprocess.PIPE)
    if "test old_profile_and_duplicate_slots ... ok" not in results.stdout.splitlines():
        raise RuntimeError(f"missing tab compatibility result: {results.stdout}")
    print("PASS tab profile compatibility")
