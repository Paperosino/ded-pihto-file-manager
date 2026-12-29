#!/usr/bin/env python3
"""Exercise the unprivileged mode only, on disposable descriptors, without a bus."""
import ctypes
import errno
import os
from pathlib import Path
import stat
import subprocess
import sys
import tempfile


def require(condition, label):
    if not condition:
        raise RuntimeError(label)


def exercise(binary):
    require(os.getuid() != 0 and os.getuid() == os.geteuid(), "ordinary account required")
    require(binary.is_file() and not binary.stat().st_mode & 0o6000, "unsafe helper mode")
    require("security.capability" not in os.listxattr(binary), "file capabilities")
    temp = Path(os.environ["TMPDIR"]).resolve(strict=True)
    fs = subprocess.check_output(["findmnt", "-n", "-o", "FSTYPE", "-T", temp], text=True)
    require(fs.strip() not in ("tmpfs", "ramfs", ""), "disk-backed TMPDIR required")

    def invoke(dst, src, *extra):
        rc = subprocess.run([binary, "--copy-owner", *extra], stdin=dst, stdout=src,
                            stderr=subprocess.DEVNULL, env={}, timeout=5).returncode
        return rc

    with tempfile.TemporaryDirectory(dir=temp) as name:
        base = Path(name)
        source = base / "source"
        target = base / "target"
        source.write_bytes(b"fixture")
        target.write_bytes(b"payload")
        target.chmod(0o600)
        original = target.stat()
        group = next((g for g in os.getgroups() if g != original.st_gid), None)
        require(group is not None, "supplementary group required for SGID probe")
        os.chown(source, -1, group)
        source.chmod(0o7750)
        with source.open("rb") as src, target.open("r+b") as dst:
            for arg in ("0", "0:0", str(target), "--recursive"):
                require(invoke(dst, src, arg) == 1, "accepted extra argument")
            require(invoke(dst, dst) == 1 and invoke(src, dst) == 1, "wrong access modes")
            with target.open("a+b") as append:
                require(invoke(append, src) == 1, "append-only stage")
            with target.open("rb") as same:
                require(invoke(dst, same) == 1, "same inode")
            os.link(target, base / "other")
            require(invoke(dst, src) == 1, "multiply linked output")
            (base / "other").unlink()
            target.chmod(0o6755)
            require(invoke(dst, src) == 1, "privileged stage")
            target.chmod(0o600)
            require(target.stat().st_gid == original.st_gid, "rejected request mutated output")
            source.rename(base / "saved")
            source.write_bytes(b"replacement")
            target.rename(base / "moved")
            target.write_bytes(b"decoy")
            decoy = target.stat()
            require(invoke(dst, src) == 0, "supplementary group failed")
            after = os.fstat(dst.fileno())
            require((after.st_dev, after.st_ino, after.st_uid, after.st_gid) ==
                    (original.st_dev, original.st_ino, original.st_uid, group), "wrong identity")
            require(target.stat().st_gid == decoy.st_gid and target.read_bytes() == b"decoy",
                    "followed replacement")
            require(dst.read() == b"payload" and src.read() == b"fixture", "data or cursor changed")
            os.fchmod(dst.fileno(), 0o1750)
            os.fchmod(dst.fileno(), 0o7750)
            require(stat.S_IMODE(os.fstat(dst.fileno()).st_mode) == 0o7750, "lost SGID or sticky")
            os.fchmod(dst.fileno(), 0o600)
            with tempfile.TemporaryFile(dir=temp) as anonymous:
                require(invoke(anonymous, src) == 0, "anonymous output")
                require(os.fstat(anonymous.fileno()).st_gid == group, "anonymous group")
            # This process's own transient procfs entry becomes root-owned.
            # Only its metadata is used. No host files are copied or modified.
            require(ctypes.CDLL(None).prctl(4, 0, 0, 0, 0) == 0, "PR_SET_DUMPABLE")
            with open("/proc/self/status", "rb") as foreign:
                require(os.fstat(foreign.fileno()).st_uid == 0, "missing foreign fixture")
                require(invoke(dst, foreign) == 1 + errno.EPERM, "expected real EPERM")
                require(foreign.tell() == 0, "read procfs data")
            end = os.fstat(dst.fileno())
            require((end.st_uid, end.st_gid) == (original.st_uid, group), "EPERM changed owner")
    print("PASS copy owner fd: identity, replacements, group, SGID, anonymous, EPERM, refusals")


if __name__ == "__main__":
    exercise(Path(sys.argv[1]).resolve(strict=True))
