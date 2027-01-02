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


def verify_hard(source, dest, before, payload):
    if not stat.S_ISDIR(dest.lstat().st_mode) or not stat.S_ISDIR(source.parent.lstat().st_mode):
        raise ValueError("unexpected link in parent path")
    if set(source.parent.iterdir()) != {source} or set(dest.iterdir()) != {dest / source.name}:
        raise ValueError("hard-link destination or source entries changed")
    for path in (source, dest / source.name):
        info = path.lstat()
        if (not stat.S_ISREG(info.st_mode) or not os.path.samestat(info, before)
                or info.st_nlink != 2 or path.read_bytes() != payload):
            raise ValueError(f"expected original inode and two links: {path}")


if __name__ == "__main__":
    home = Path("/work/home")
    kind = os.environ["LINK_KIND"]
    if kind == "hard":
        dest = home.parent / "dest"
        dest.mkdir()
        source = home / "hard # %20.txt"
        payload = b"hard link\x00original\n"
        source.write_bytes(payload)
        before = source.lstat()
        if before.st_nlink != 1 or before.st_dev != dest.stat().st_dev:
            raise ValueError("expected one source name on the destination volume")
    elif kind == "symbolic":
        before = prepare(home)
    else:
        raise ValueError(kind)
    result = subprocess.run(["/app"], env={**os.environ, "LD_PRELOAD": "/probe.so"},
                            stdout=subprocess.PIPE, check=True)
    sys.stderr.buffer.write(result.stdout)
    if result.stdout.splitlines().count(f"CHECK {kind} publication".encode()) != 1:
        raise ValueError("missing keyboard completion")
    if kind == "hard":
        verify_hard(source, dest, before, payload)
        print("PASS keyboard copyTo hard link and inode")
    else:
        verify(home, before)
        print("PASS keyboard Ctrl+Alt+L four literal link targets")
