"""Check both effects independently before comparing the two sandbox trees."""
import os
import stat
import sys
from pathlib import Path


def check(root, mode):
    def require(ok, message):
        if not ok:
            raise SystemExit(f"{root.name}: {message}")

    home = root / "home"
    src = root / "src/payload.txt"
    dst = home / src.name
    require({p.name for p in home.iterdir()} == {"anchor", src.name}, "unexpected destination entries")
    guard = home / "anchor"
    if mode == "move":
        require({p.name for p in guard.iterdir()} == {"src", "guard"}, "ancestor changed")
        src = guard / "src/payload.txt"
        guard = guard / "guard"
        require((root / "before").read_text().strip() == f"{dst.lstat().st_dev}:{dst.lstat().st_ino}",
                "same-filesystem move lost identity")
    require(guard.read_bytes() == b"anchor", "anchor changed")
    expected = set() if mode == "move" else {src.name}
    require({p.name for p in src.parent.iterdir()} == expected, "wrong source disposition")
    payload = b"paired\0payload\xff\n"
    if mode != "move":
        old = src.lstat()
        require(stat.S_ISREG(old.st_mode) and src.read_bytes() == payload, "source changed")
        require(f"{old.st_dev}:{old.st_ino}" == (root / "before").read_text().strip(), "source replaced")
    if mode == "link":
        require(dst.is_symlink(), "expected a symbolic link")
        # Absolute paths refer to the sandbox. Never follow them on the host.
        target = os.readlink(dst)
        require(os.path.normpath(os.path.join("/work/home", target)) == "/work/src/payload.txt",
                "wrong symbolic link target")
        return target
    require(stat.S_ISREG(dst.lstat().st_mode), "expected a regular destination")
    if mode == "copy":
        require(not dst.samefile(src), "copy is a hard link")
    data = dst.read_bytes()
    require(data == payload, "destination bytes changed")
    return data


if __name__ == "__main__":
    out, action = sys.argv[1:]
    if action not in ("copy", "move", "link"):
        raise SystemExit("unknown action")
    if check(Path(out) / f"{action}-drop", action) != check(Path(out) / f"{action}-keys", action):
        raise SystemExit(f"{action}: drop and paste differ")
    print(f"PASS FileDrop and keyboard paste {action} on disk")
