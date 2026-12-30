"""Independent disk checks across keyboard-only APP sessions."""
import json
import os
from pathlib import Path
import sqlite3
import stat
import sys

PALETTE = b'# keep order\n[tags]\nember = { color = "red", order = 4 }\nocean = { color = "blue", order = 8 }\n'
TAGS = {"create": b"keep,ember", "conflict": b"keep,ember", "rename": b"keep,ocean",
        "remove": b"keep", "reopen": b"keep"}
FILES = {"a.txt": b"protected\0payload\n", "z.txt": b"another file\n"}


def check(root, stage, identities=None):
    home = root / "home"
    palette = root / "config/hics-fm/tags.toml"
    local = stage.startswith("local-")
    stage = stage.removeprefix("local-")
    prepare = stage == "prepare"
    if prepare:
        if any(home.iterdir()) or palette.exists():
            raise ValueError("expected an empty profile")
        palette.write_bytes(PALETTE)
    if palette.is_symlink() or palette.read_bytes() != PALETTE:
        raise ValueError("palette or order changed")
    observed = {}
    for name, payload in FILES.items():
        path = home / name
        attrs = {"user.control": b"keep\0me", "user.xdg.rating": b"5",
                 "user.xdg.tags": b"ember,keep" if name == "z.txt" else b"keep"}
        fallback = local and name == "a.txt"
        if fallback:
            del attrs["user.xdg.tags"]
        if prepare:
            path.write_bytes(payload)
            for key, value in attrs.items():
                os.setxattr(path, key, value, os.XATTR_CREATE)
            if fallback:
                path.chmod(0o444)
                try:
                    os.setxattr(path, "user.xdg.tags", b"probe", os.XATTR_CREATE)
                except PermissionError:
                    pass
                else:
                    raise ValueError("fixture permits xattr writes")
        elif fallback:
            meta = root / "cache/hics-fm/meta.sqlite"
            with sqlite3.connect(meta.as_uri() + "?mode=ro", uri=True) as db:
                rows = db.execute("SELECT value, portable FROM own_attr WHERE dev=? AND ino=? AND field=?",
                                  (path.stat().st_dev, path.stat().st_ino, "user.xdg.tags")).fetchall()
            expected = "keep" if stage == "seed" else TAGS[stage].decode()
            if rows != [(expected, 0)]:
                raise ValueError(f"{stage}: wrong local tag row {rows!r}")
        elif name == "a.txt":
            attrs["user.xdg.tags"] = TAGS[stage]
        info = path.lstat()
        if not stat.S_ISREG(info.st_mode) or info.st_nlink != 1 or path.read_bytes() != payload:
            raise ValueError(f"{name}: type, link count or payload changed")
        observed[name] = [info.st_dev, info.st_ino, info.st_mode, info.st_uid, info.st_gid, info.st_mtime_ns]
        actual = {k: os.getxattr(path, k) for k in os.listxattr(path) if k.startswith("user.")}
        if actual != attrs:
            raise ValueError(f"{stage} {name}: unexpected attributes {actual!r}")
    if set(p.name for p in home.iterdir()) != set(FILES):
        raise ValueError("unexpected neighbour")
    if prepare:
        return json.dumps(observed)
    if observed != json.loads(identities):
        raise ValueError("identity, permissions, owner or modification time changed")


if __name__ == "__main__":
    result = check(Path(sys.argv[2]), sys.argv[1], sys.argv[3] if len(sys.argv) > 3 else None)
    if result:
        print(result)
