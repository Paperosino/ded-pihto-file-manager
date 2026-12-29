"""Independent disk evidence for §15 copy and same-mount cut/paste."""
from pathlib import Path
import stat
import sys


def check(root, action):
    if action not in ("copy", "move"):
        raise ValueError("unexpected publication action")
    source = root / "home"
    target = root / ("dest" if action == "copy" else "move")
    first, last, middle = map(int, root.with_suffix(".before").read_text().splitlines())
    originals = {"a": (b"source", first), "z": (b"second", last)}

    def verify(folder, expected):
        if not stat.S_ISDIR(folder.lstat().st_mode) or set(p.name for p in folder.iterdir()) != set(expected):
            raise ValueError(f"unexpected entries in {folder}")
        for name, (payload, identity) in expected.items():
            path = folder / name
            info = path.lstat()
            if not stat.S_ISREG(info.st_mode) or info.st_nlink != 1 or info.st_size != len(payload):
                raise ValueError(f"not an independent regular file of expected size: {path}")
            if path.read_bytes() != payload or (identity is not None and info.st_ino != identity):
                raise ValueError(f"wrong bytes or inode: {path}")

    verify(source, originals if action == "copy" else {})
    published = originals if action == "move" else {k: (v[0], None) for k, v in originals.items()}
    verify(target, {**published, "m": (b"untouched", middle)})


if __name__ == "__main__":
    check(Path(sys.argv[1]), sys.argv[2])
