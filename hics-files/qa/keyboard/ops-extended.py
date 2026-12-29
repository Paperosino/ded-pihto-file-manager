"""Disk oracle for keyboard-only §8.2.3 cases. Does not drive the application."""
from pathlib import Path
import stat
import sys


def require(ok, reason):
    if not ok:
        raise ValueError(reason)


def contents(directory, expected):
    require(stat.S_ISDIR(directory.lstat().st_mode), f"not a directory: {directory}")
    actual = {p.name for p in directory.iterdir()}
    require(actual == set(expected), f"unexpected entries in {directory}: {actual ^ set(expected)}")


def check_file(path, data):
    info = path.lstat()
    require(stat.S_ISREG(info.st_mode) and info.st_size == len(data), f"wrong file: {path}")
    require(path.read_bytes() == data, f"changed bytes: {path}")


def run(stage, root):
    mode = root.name
    require(stage in ("prepare", "verify"), "invalid stage")
    require(mode in ("partial", "dismiss", "cancel-name", "second"), "invalid scenario")
    home, dest = root / "home", root / "dest"
    if mode == "partial":
        files = {f"{i:02}.bin": bytes([i, 0, 255]) * 128 for i in range(10)}
        denied = "05.bin"
        if stage == "prepare":
            contents(home, [])
            contents(dest, [])
            for name, data in files.items():
                (home / name).write_bytes(data)
            (home / denied).chmod(0)
            return
        contents(home, files)
        contents(dest, files.keys() - {denied})
        path = home / denied
        # Read the original after the app exits, restoring its denied mode afterwards.
        require(stat.S_ISREG(path.lstat().st_mode) and path.stat().st_nlink == 1
                and stat.S_IMODE(path.stat().st_mode) == 0, "denied source replaced or mode changed")
        path.chmod(0o400)
        try:
            for name, data in files.items():
                check_file(home / name, data)
                if name != denied:
                    check_file(dest / name, data)
                    require(not (dest / name).samefile(home / name), f"hard link: {name}")
        finally:
            path.chmod(0)
        return
    templates = home / "Templates"
    files = {"A.txt": b"wrong template\n", "B.txt": "Привет!\0tail\n".encode()}
    if stage == "prepare":
        contents(home, [])
        templates.mkdir()
        for name, data in files.items():
            (templates / name).write_bytes(data)
        return
    contents(home, ["Templates", "result.txt"] if mode == "second" else ["Templates"])
    contents(dest, [])
    contents(templates, files)
    for name, data in files.items():
        check_file(templates / name, data)
    if mode == "second":
        result = home / "result.txt"
        check_file(result, files["B.txt"])
        require(not result.samefile(templates / "B.txt"), "new file aliases the template")


if __name__ == "__main__":
    run(sys.argv[1], Path(sys.argv[2]))
