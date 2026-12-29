"""Independent profile and inode checks after each application exit."""
import os
from pathlib import Path
import stat
import sys
import tomllib

INITIAL = b'# retained\n[tags.Orchid]\ncolor = "blue"\nrank = 7\n[tags.first]\ncolor = "pink"\n'
DATA = b"unchanged\x00metadata\n"


def check(root, stage, inode=None):
    folder = root / "home"
    file = folder / "sample.txt"
    palette = root / "config/hics-fm/tags.toml"
    if stage == "prepare":
        if any(folder.iterdir()) or palette.exists():
            raise ValueError("expected fresh profile")
        palette.write_bytes(INITIAL)
        file.write_bytes(DATA)
        os.setxattr(file, "user.xdg.tags", b"first,orchid", os.XATTR_CREATE)
        return file.stat().st_ino
    info = file.lstat()
    if (set(folder.iterdir()) != {file} or not stat.S_ISREG(info.st_mode)
            or info.st_ino != inode or file.read_bytes() != DATA):
        raise ValueError("unexpected file identity, contents or neighbours")
    attrs = {k: os.getxattr(file, k) for k in os.listxattr(file) if k.startswith("user.")}
    if attrs != {"user.xdg.tags": b"first,orchid"}:
        raise ValueError("tag color changed file metadata")
    if not stat.S_ISREG(palette.lstat().st_mode):
        raise ValueError("palette is not a regular file")
    raw = palette.read_bytes()
    if stage == "cancel" and raw != INITIAL:
        raise ValueError("Escape changed palette bytes")
    color = {"cancel": "blue", "keyboard": "purple", "pointer": "green", "clear": None}[stage]
    expected = tomllib.loads(INITIAL.decode())
    orchid = expected["tags"]["Orchid"]
    if color:
        orchid["color"] = color
    else:
        del orchid["color"]
    if tomllib.loads(raw.decode()) != expected or b"# retained" not in raw:
        raise ValueError(f"wrong palette after {stage}")


if __name__ == "__main__":
    result = check(Path(sys.argv[2]), sys.argv[1], int(sys.argv[3]) if len(sys.argv) > 3 else None)
    if result is not None:
        print(result)
