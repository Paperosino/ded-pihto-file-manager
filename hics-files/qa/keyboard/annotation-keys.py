"""Disk oracle for keyboard metadata editing, independent of the Qt model."""
import json
import os
from pathlib import Path
import stat
import sys

PALETTE = b'[tags.orchid]\ncolor = "purple"\n'
DATA = b"unchanged\x00metadata sample\n"


def check(root, stage, inode=None):
    folder = root / "home"
    file = folder / "sample.txt"
    config = root / "config/hics-fm"
    palette = config / "tags.toml"
    if stage == "prepare":
        if any(folder.iterdir()) or palette.exists():
            raise ValueError("expected fresh profile")
        palette.write_bytes(PALETTE)
        file.write_bytes(DATA)
        os.setxattr(file, "user.control", b"unrelated", os.XATTR_CREATE)
        return file.stat().st_ino
    expected = {"edit": "field:ticket", "reopen": "xdg-rating"}[stage]
    info = file.lstat()
    if (set(folder.iterdir()) != {file} or not stat.S_ISREG(info.st_mode)
            or info.st_ino != inode or file.read_bytes() != DATA):
        raise ValueError("unexpected file identity, contents or neighbours")
    if palette.read_bytes() != PALETTE:
        raise ValueError("preconfigured palette changed")
    for key, value in {"user.control": b"unrelated", "user.xdg.tags": b"orchid",
                       "user.xdg.rating": b"5"}.items():
        if os.getxattr(file, key) != value:
            raise ValueError(f"wrong value for {key}")
    if json.loads(os.getxattr(file, "user.hics.fields")) != {"ticket": "7319"}:
        raise ValueError("wrong custom field")
    views = json.loads((config / "views.json").read_bytes())["views"]
    state = views["file:///work/home"]
    if state["mode"] != "details" or state["propertyColumn"] != expected:
        raise ValueError(f"expected saved details column {expected}")


if __name__ == "__main__":
    result = check(Path(sys.argv[2]), sys.argv[1], int(sys.argv[3]) if len(sys.argv) > 3 else None)
    if result is not None:
        print(result)
