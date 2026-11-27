#!/usr/bin/env python3
"""End-to-end stat CLI checks against a private, automatically removed directory."""
import json
import os
from pathlib import Path
import subprocess
import tempfile

root = Path(__file__).resolve().parents[1]
binary = os.fsencode(root / "target/debug/hics-fm-cli")

def stat(path, *options):
    result = subprocess.run([binary, b"stat", path, b"--json", *options],
                            capture_output=True, timeout=10, check=True)
    return json.loads(result.stdout)

with tempfile.TemporaryDirectory(prefix="hics-fm-cli-stat-") as directory:
    base = os.fsencode(directory)
    raw = base + b"/raw-\xff"
    with open(raw, "wb") as output:
        output.write(b"seven!!")
    os.symlink(b"raw-\xff", base + b"/link")
    os.symlink(b"missing", base + b"/broken")
    data = stat(raw, b"--refresh")
    assert data["size"] == 7 and data["kind"] == "File"
    assert data["uri"].endswith("raw-%FF")
    assert data["mtime"]["nsec"] in range(1_000_000_000)
    assert data["mode"] is not None
    assert stat(base + b"/link")["kind"] == "Symlink"
    followed = stat(base + b"/link", b"--follow")
    assert (followed["dev"], followed["ino"]) == (data["dev"], data["ino"])
    assert stat(base + b"/broken")["kind"] == "Symlink"
    for args in ([b"stat", base + b"/broken", b"--follow"],
                 [b"stat", b"relative"], [b"list", base, b"--follow"],
                 [b"stat", raw, b"--hidden"]):
        result = subprocess.run([binary, *args], capture_output=True, timeout=10)
        assert result.returncode != 0, args
print("PASS: CLI stat JSON, raw bytes, refresh, symlink policies, errors and option validation")
