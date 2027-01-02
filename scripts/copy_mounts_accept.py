"""Resolve both guest executables from the current locked workspace, never by mtime."""
import json
import os
from pathlib import Path
import subprocess

TARGETS = ("copy_mounts_native", "copy_mixed_window")


def binaries(lines):
    found = {}
    for line in lines:
        msg = json.loads(line)
        if msg.get("reason") != "compiler-artifact":
            continue
        target = msg["target"]
        name = target["name"]
        if name not in TARGETS or target["kind"] != ["test"] or not msg["profile"]["test"]:
            continue
        path = msg.get("executable")
        if not path or not Path(path).is_absolute() or name in found:
            raise ValueError(f"invalid or ambiguous native test binary: {name}")
        found[name] = path
    if set(found) != set(TARGETS):
        raise ValueError("both native and engine test binaries are required")
    return [found[name] for name in TARGETS]


if __name__ == "__main__":
    result = subprocess.run(["cargo", "test", "--workspace", "--locked", "--offline",
                             "--no-run", "--message-format=json"], stdout=subprocess.PIPE,
                            check=True, timeout=1800)
    args = binaries(result.stdout.splitlines())
    os.environ["TMPDIR"] = "/var/tmp/dpfm/tmp"
    os.execvp("bash", ["bash", "scripts/test-copy-mounts-guest.sh", *args])
