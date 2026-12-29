"""Disk oracle in a separate process. Release Undo only for the exact grouped files."""
import os
from pathlib import Path
import stat
import subprocess
import sys

FILES = {f"{i} item.txt": bytes([i]) + b"\0payload\n" for i in range(5)}


def entries(folder, expected):
    if not stat.S_ISDIR(folder.lstat().st_mode):
        raise ValueError(f"not a real directory: {folder}")
    names = {path.name for path in folder.iterdir()}
    if names != set(expected):
        raise ValueError(f"unexpected entries at {folder}: {names ^ set(expected)}")


def observe(folder):
    entries(folder, FILES)
    identities = {}
    for name, payload in FILES.items():
        path = folder / name
        info = path.lstat()
        if not stat.S_ISREG(info.st_mode) or info.st_nlink != 1:
            raise ValueError(f"not an independent file: {path}")
        if info.st_size != len(payload) or path.read_bytes() != payload:
            raise ValueError(f"wrong bytes: {path}")
        identities[name] = (info.st_dev, info.st_ino)
    return identities


def prepare(home):
    entries(home, [])
    for name, data in FILES.items():
        (home / name).write_bytes(data)
    return observe(home)


def verify(home, before, grouped):
    if grouped:
        entries(home, ["bundle"])
    if observe(home / "bundle" if grouped else home) != before:
        raise ValueError("the five original files were not moved intact")


def exercise():
    home = Path("/work/home")
    before = prepare(home)
    grouped = restored = False
    with subprocess.Popen(["/app"], env={**os.environ, "LD_PRELOAD": "/probe.so"},
                          stdin=subprocess.PIPE, stdout=subprocess.PIPE) as app:
        for line in app.stdout:
            sys.stderr.buffer.write(line)
            if line == b"CHECK grouped\n" and not grouped:
                verify(home, before, True)
                grouped = True
                app.stdin.write(b"Z")
                app.stdin.flush()
            elif line == b"CHECK restored\n" and grouped and not restored:
                verify(home, before, False)
                restored = True
            elif line.startswith(b"CHECK "):
                raise ValueError(f"unexpected checkpoint: {line!r}")
        code = app.wait()
    if code or not restored:
        raise RuntimeError(f"incomplete group-selection run: exit={code}, grouped={grouped}")
    verify(home, before, False)
    print("PASS keyboard groupSelection five original files and one Ctrl+Z")


if __name__ == "__main__":
    exercise()
