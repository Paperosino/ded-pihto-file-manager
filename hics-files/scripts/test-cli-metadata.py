#!/usr/bin/env python3
"""End-to-end stat CLI checks against a private, automatically removed directory."""
import json
import os
from pathlib import Path
import subprocess
import tempfile
from fixture_checks import expect_equal

root = Path(__file__).resolve().parents[1]
binary = os.fsencode(Path(os.environ.get("CARGO_TARGET_DIR", root / "target")) / "debug/hics-fm-cli")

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
    expect_equal(data["size"], 7, case="refreshed raw file length")
    expect_equal(data["kind"], "File", case="refreshed raw file kind")
    expect_equal(data["uri"].endswith("raw-%FF"), True, case="preserve non-UTF-8 URI suffix")
    nanos = data["mtime"]["nsec"]
    if nanos not in range(1_000_000_000):
        raise AssertionError(f"raw file mtime expected nanoseconds in [0, 10^9), actual {nanos}")
    expect_equal(data["mode"] is not None, True, case="raw file mode available")
    expect_equal(stat(base + b"/link")["kind"], "Symlink", case="default no-follow")
    followed = stat(base + b"/link", b"--follow")
    expect_equal((followed["dev"], followed["ino"]), (data["dev"], data["ino"]),
                 case="follow resolves to the original device and inode")
    expect_equal(stat(base + b"/broken")["kind"], "Symlink", case="dangling link remains visible")
    for args in ([b"stat", base + b"/broken", b"--follow"],
                 [b"stat", b"relative"], [b"list", base, b"--follow"],
                 [b"stat", raw, b"--hidden"]):
        result = subprocess.run([binary, *args], capture_output=True, timeout=10)
        if result.returncode == 0:
            raise AssertionError(f"{args[0]!r} {args[-1]!r} should fail, returned zero")
print("PASS: CLI stat JSON, raw bytes, refresh, symlink policies, errors and option validation")
