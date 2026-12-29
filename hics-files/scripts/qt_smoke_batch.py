"""One locked T5/T6 build. No persisted cache or user-supplied commands."""
import fcntl
import hashlib
import json
import os
from pathlib import Path
import stat
import subprocess

from qt_build_plan import LOCK, FEATURES, smoke_plan, unique


def check(ok):
    if not ok:
        raise ValueError("unverified Qt smoke build")


def artifact(log, root, target):
    app = target / "debug/hics-fm-app"
    crate = root / "crates/hics-fm-app"
    found = finished = False
    for line in log.splitlines():
        obj = json.loads(line, object_pairs_hook=unique)
        check(isinstance(obj, dict) and not finished)
        if obj.get("reason") == "build-finished":
            check(obj.get("success") is True)
            finished = True
        elif obj.get("reason") == "compiler-artifact":
            info = obj.get("target")
            check(isinstance(info, dict))
            if info.get("name") != app.name:
                continue
            check(not found and info.get("kind") == ["bin"]
                  and info.get("src_path") == str(crate / "src/main.rs")
                  and obj.get("manifest_path") == str(crate / "Cargo.toml")
                  and obj.get("executable") == str(app)
                  and isinstance(obj.get("filenames"), list) and str(app) in obj["filenames"]
                  and isinstance(obj.get("profile"), dict) and obj["profile"].get("test") is False
                  and isinstance(obj.get("features"), list)
                  and all(isinstance(f, str) for f in obj["features"])
                  and sorted(obj["features"]) == sorted(FEATURES | {"default"}))
            found = True
    check(found and finished)
    return app


def identity(path):
    check(path.resolve(strict=True) == path and stat.S_ISREG(path.lstat().st_mode)
          and os.access(path, os.X_OK))
    with path.open("rb") as stream:
        info = os.fstat(stream.fileno())
        check(info.st_size > 0)
        digest = hashlib.file_digest(stream, "sha256").digest()
    current = path.lstat()
    check(os.path.samestat(info, current) and info.st_ctime_ns == current.st_ctime_ns)
    return info.st_dev, info.st_ino, info.st_size, info.st_ctime_ns, digest


def revision(root):
    def git(*args):
        return subprocess.check_output(["git", *args], cwd=root)
    check(not git("status", "--porcelain"))
    return git("rev-parse", "HEAD")


def dispatch(levels, root, target, scratch, run, consume):
    with open(LOCK, "a", opener=lambda path, flags: os.open(path, flags | os.O_NOFOLLOW)) as lease:
        check(stat.S_ISREG(os.fstat(lease.fileno()).st_mode))
        fcntl.flock(lease, fcntl.LOCK_EX | fcntl.LOCK_NB)
        argv, consumers = smoke_plan(levels, target)
        check(subprocess.check_output(["findmnt", "-n", "-o", "FSTYPE", "-T",
                                       target if target.exists() else target.parent],
                                      text=True).strip() not in ("", "tmpfs", "ramfs"))
        tip = revision(root)
        inherited = (lease.fileno(),)
        result = run(argv, cwd=root, stdout=subprocess.PIPE, pass_fds=inherited)
        check(result.returncode == 0)
        app = artifact(result.stdout, root, target)
        expected = identity(app)

        def verify():
            check(identity(app) == expected)

        for n in consumers:
            check(revision(root) == tip)
            folder = scratch / f"T{n}"
            folder.mkdir()
            consume(n, folder, app, verify, inherited)
        verify()
        check(revision(root) == tip)
