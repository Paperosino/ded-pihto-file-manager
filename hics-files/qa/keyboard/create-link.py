"""Verify literal byte targets and original identities after the application exits."""
import os
from pathlib import Path
import stat
import subprocess
import sys

FILES = {"note.txt": b"original\n", "note (2).txt": b"occupied\n",
         "цвет # %20.txt": b"literal\x00bytes\n"}
DIRECTORY = "folder with space"


def prepare(home):
    if any(home.iterdir()):
        raise ValueError("expected an empty profile")
    for name, payload in FILES.items():
        (home / name).write_bytes(payload)
    (home / DIRECTORY).mkdir()
    (home / DIRECTORY / "sentinel").write_bytes(b"untouched")
    return {path: path.lstat() for path in home.rglob("*")}


def verify(home, before):
    for path, info in before.items():
        current = path.lstat()
        if (not os.path.samestat(info, current) or current.st_mode != info.st_mode
                or current.st_nlink != info.st_nlink):
            raise ValueError(f"source replaced or linked as hard link: {path}")
    for name, payload in FILES.items():
        if (home / name).read_bytes() != payload:
            raise ValueError(f"source data changed: {name}")
    folder = home / DIRECTORY
    if list(folder.iterdir()) != [folder / "sentinel"] or (folder / "sentinel").read_bytes() != b"untouched":
        raise ValueError("source directory changed")
    expected = {os.fsencode(p): p for p in before if p.parent == home}
    for path in home.iterdir():
        if path in before:
            continue
        if not stat.S_ISLNK(path.lstat().st_mode):
            raise ValueError(f"unexpected non-link: {path}")
        target = os.readlink(os.fsencode(path))
        original = expected.pop(target, None)
        if original is None or not os.path.samestat(path.stat(), before[original]):
            raise ValueError(f"wrong, duplicate or dangling target: {target!r}")
    if expected:
        raise ValueError(f"missing targets: {sorted(expected)}")


if __name__ == "__main__":
    home = Path("/work/home")
    before = prepare(home)
    result = subprocess.run(["/app"], env={**os.environ, "LD_PRELOAD": "/probe.so"},
                            stdout=subprocess.PIPE, check=True)
    sys.stderr.buffer.write(result.stdout)
    if result.stdout.splitlines().count(b"CHECK symbolic publication") != 1:
        raise ValueError("missing keyboard completion")
    verify(home, before)
    print("PASS keyboard Ctrl+Alt+L four literal link targets")
