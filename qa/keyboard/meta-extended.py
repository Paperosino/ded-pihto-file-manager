"""Independent disk checks between two keyboard-driven application processes."""
from pathlib import Path
import stat
import sys

ORIGINAL = b"original\x00bytes\n"
EXISTING = b"destination\x00bytes\n"


def require(ok, label):
    if not ok:
        raise ValueError(label)


def entries(path, names):
    require(stat.S_ISDIR(path.lstat().st_mode), f"not a directory: {path}")
    actual = {p.name for p in path.iterdir()}
    require(actual == set(names), f"wrong entries at {path}: {actual ^ set(names)}")


def item(path, payload, inode=None):
    info = path.lstat()
    require(stat.S_ISREG(info.st_mode) and info.st_nlink == 1, f"not an independent file: {path}")
    require(info.st_size == len(payload) and path.read_bytes() == payload, f"wrong bytes: {path}")
    if inode is not None:
        require(info.st_ino == inode, f"identity changed: {path}")


def run(root, mode, stage, inode=None):
    require(mode in ("rename", "move", "trash", "create", "replace", "merge", "replace-folder", "replace-all", "mixed-replace", "mixed-merge"), "bad case")
    require(stage in ("prepare", "apply", "undo", "blocked"), "bad stage")
    home, dest = root / "home", root / "dest"
    if mode in ("mixed-replace", "mixed-merge"):
        names = ["a.txt", "bundle"]
        if stage == "prepare":
            for folder, leaf, data in [(home, "new", ORIGINAL), (dest, "old", EXISTING)]:
                entries(folder, [])
                (folder / "a.txt").write_bytes(data + b"file")
                (folder / "bundle").mkdir()
                (folder / "bundle" / leaf).write_bytes(data + b"child")
            return (dest / "a.txt").stat().st_ino
        require(stage in ("blocked", "apply") and inode is not None, "missing original target")
        replace = stage == "apply" and mode == "mixed-replace"
        entries(home, names)
        entries(home / "bundle", ["new"])
        item(home / "a.txt", ORIGINAL + b"file")
        item(home / "bundle/new", ORIGINAL + b"child")
        entries(dest, names + ["a (2).txt", "bundle (2)"] if replace else names)
        item(dest / ("a (2).txt" if replace else "a.txt"), EXISTING + b"file", inode)
        old = dest / ("bundle (2)" if replace else "bundle")
        entries(old, ["old", "new"] if stage == "apply" and not replace else ["old"])
        item(old / "old", EXISTING + b"child")
        if replace:
            item(dest / "a.txt", ORIGINAL + b"file")
            entries(dest / "bundle", ["new"])
        if stage == "apply":
            item(dest / "bundle/new", ORIGINAL + b"child")
        return
    if mode == "replace-all":
        names = [f"entry-{i:03}.txt" for i in range(100)]
        if stage == "prepare":
            entries(home, [])
            entries(dest, [])
            for name in names:
                (home / name).write_bytes(ORIGINAL + name.encode())
                (dest / name).write_bytes(EXISTING + name.encode())
            return (home / names[0]).stat().st_ino
        require(stage in ("blocked", "apply"), "unexpected batch replay")
        entries(home, names)
        backups = [name.replace(".txt", " (2).txt") for name in names]
        entries(dest, names + backups if stage == "apply" else names)
        for name, backup in zip(names, backups, strict=True):
            item(home / name, ORIGINAL + name.encode(), inode if name == names[0] else None)
            item(dest / name, (ORIGINAL if stage == "apply" else EXISTING) + name.encode())
            if stage == "apply":
                item(dest / backup, EXISTING + name.encode())
        return
    if stage == "prepare":
        entries(home, [])
        entries(dest, [])
        if mode in ("merge", "replace-folder"):
            (home / "bundle").mkdir()
            (dest / "bundle").mkdir()
            (home / "bundle/new").write_bytes(ORIGINAL)
            (dest / "bundle/old").write_bytes(EXISTING)
            return (home / "bundle/new").stat().st_ino
        (home / "a.txt").write_bytes(ORIGINAL)
        if mode == "replace":
            (dest / "a.txt").write_bytes(EXISTING)
        return (home / "a.txt").stat().st_ino

    require(inode is not None and inode > 0, "missing source inode")
    if mode == "replace-folder" and stage == "apply":
        entries(home, ["bundle"])
        entries(home / "bundle", ["new"])
        entries(dest, ["bundle", "bundle (2)"])
        entries(dest / "bundle", ["new"])
        entries(dest / "bundle (2)", ["old"])
        item(home / "bundle/new", ORIGINAL, inode)
        item(dest / "bundle/new", ORIGINAL)
        item(dest / "bundle (2)/old", EXISTING)
        return
    if mode in ("replace", "merge", "replace-folder"):
        require(stage != "undo", "unexpected conflict replay")
        if mode == "replace":
            entries(home, ["a.txt"])
            entries(dest, ["a.txt", "a (2).txt"] if stage == "apply" else ["a.txt"])
            if stage == "apply":
                item(dest / "a (2).txt", EXISTING)
            item(home / "a.txt", ORIGINAL, inode)
            item(dest / "a.txt", ORIGINAL if stage == "apply" else EXISTING)
        else:
            entries(home, ["bundle"])
            entries(dest, ["bundle"])
            entries(home / "bundle", ["new"])
            entries(dest / "bundle", ["old", "new"] if stage == "apply" else ["old"])
            item(home / "bundle/new", ORIGINAL, inode)
            item(dest / "bundle/old", EXISTING)
            if stage == "apply":
                item(dest / "bundle/new", ORIGINAL)
        return

    require(stage != "blocked", "missing undo result")
    applied = stage == "apply"
    names = ["a.txt"] if not applied or mode == "create" else []
    if applied and mode in ("rename", "create"):
        names.append("result.txt")
    entries(home, names)
    entries(dest, ["a.txt"] if applied and mode == "move" else [])
    if not applied or mode == "create":
        item(home / "a.txt", ORIGINAL, inode)
    if applied and mode == "move":
        item(dest / "a.txt", ORIGINAL, inode)
    if applied and mode == "rename":
        item(home / "result.txt", ORIGINAL, inode)
    if applied and mode == "create":
        item(home / "result.txt", b"")
    if mode == "trash":
        trash = root / "data/Trash"
        entries(trash / "files", ["a.txt"] if applied else [])
        entries(trash / "info", ["a.txt.trashinfo"] if applied else [])
        if applied:
            item(trash / "files/a.txt", ORIGINAL, inode)
            lines = (trash / "info/a.txt.trashinfo").read_bytes().splitlines()
            require(b"Path=/work/home/a.txt" in lines, "trash receipt destination mismatch")


if __name__ == "__main__":
    stage, mode, directory, *extra = sys.argv[1:]
    result = run(Path(directory), mode, stage, int(extra[0]) if extra else None)
    if stage == "prepare":
        print(result)
