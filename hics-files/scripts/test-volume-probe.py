#!/usr/bin/env python3
"""Exercise target-local probing on disk, including real SIGINT during xattr work."""
import json
from pathlib import Path
import subprocess
import sys
import tempfile

cli = Path(sys.argv[1]).resolve(strict=True)
with tempfile.TemporaryDirectory() as work:
    root = Path(work)
    sentinel = root / ".hics-probe-existing"
    sentinel.mkdir()
    cmd = [cli, "--probe", root, root]
    rows = list(map(json.loads, subprocess.check_output(cmd, timeout=10).splitlines()))
    first, second = rows
    assert not first["cached"] and second == dict(first, cached=True), rows
    if subprocess.check_output(["stat", "-f", "-c", "%T", root]).strip() == b"btrfs":
        assert all(first[k] for k in ("reflink", "sparse", "acl", "xattr", "btime")), rows
    print("PASS volume", first)
    for fault in ("error=ENOSPC", "signal=SIGINT:delay_exit=200ms"):
        result = subprocess.run(["strace", "-qq", "-f", "-e", "trace=fsetxattr",
                                 "-e", "inject=fsetxattr:" + fault + ":when=1", *cmd],
                                capture_output=True, timeout=10)
        assert result.returncode == 3 and b'"event":"failed"' in result.stdout, result
        assert b"fsetxattr(" in result.stderr and fault.split("=")[1].split(":")[0].encode() in result.stderr, result
        assert list(root.iterdir()) == [sentinel] and sentinel.is_dir(), list(root.iterdir())
        print("PASS clean after", fault)
