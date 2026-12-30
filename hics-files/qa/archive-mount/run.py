"""Real, private FUSE mounts. Only kill children of this test and never clean through a mount."""
import errno
import json
import mmap
import os
from pathlib import Path
import select
import subprocess
import sys
import tempfile
import time
import zipfile

CLI = Path(sys.argv[1]).resolve(strict=True)
BLOCK = 64 << 20


def require(ok, message):
    if not ok:
        raise AssertionError(message)


def mounted(path):
    for line in Path("/proc/self/mountinfo").read_text().splitlines():
        if line.split()[4] == str(path):
            return line
    return ""


def start():
    process = subprocess.Popen([CLI, "archive", "mount", source], stdout=subprocess.PIPE, env=env)
    children.append(process)
    require(select.select([process.stdout], [], [], 20)[0], "no mount reply")
    line = process.stdout.readline()
    require(line, "mount failed")
    path = Path(json.loads(line))
    require(path.parent == base and len(path.name) == 26, path)
    info = mounted(path)
    require(" - fuse.hics-archive hics-archive " in info, info)
    require({"ro", "noexec", "nosuid", "nodev"} <= set(info.split()[5].split(",")), info)
    require("default_permissions" in info and "allow_other" not in info, info)
    # Session::new has mounted the filesystem when the CLI prints the path,
    # but session.run() may not yet have serviced a single FUSE request.
    # Require a fresh lookup and getattr, with no inherited directory handle.
    verify_ready(process, path, info)
    return process, path


def verify_ready(process, path, info):
    member = path / "dir/0"
    result = subprocess.run(
        ["stat", "--format=%s", "--", member], capture_output=True, timeout=10,
        env=dict(env, LC_ALL="C"), check=True,
    )
    require(result.stdout == f"{BLOCK}\n".encode(), "unexpected mounted member size")
    require(process.poll() is None and mounted(path) == info, "mount changed before readiness")


def denied(call):
    try:
        call()
    except OSError as exc:
        require(exc.errno == errno.EROFS, exc)
    else:
        raise AssertionError("mutation succeeded")


def cached(process):
    ids = set()
    for fd in Path(f"/proc/{process.pid}/fd").iterdir():
        try:
            st = fd.stat()
            if st.st_nlink == 0 and st.st_size == BLOCK:
                ids.add(st.st_ino)
        except FileNotFoundError:
            continue
    return ids


def read_block(path, i):
    with (path / "dir" / str(i)).open("rb") as f:
        for _ in range(64):
            require(f.read(1 << 20) == bytes([i]) * (1 << 20), i)
        require(not f.read(1), "excess bytes")


def wait_gone(path):
    until = time.monotonic() + 8
    while mounted(path) and time.monotonic() < until:
        time.sleep(0.02)
    require(not mounted(path), "orphan mount")


def exercise():
    with zipfile.ZipFile(source, "w") as archive:
        for i in range(16):
            archive.writestr(f"dir/{i}", bytes([i]) * BLOCK)
        archive.writestr("dir/empty", b"")
    policy = Path("/etc/fuse.conf")
    if not policy.exists() or not any(line.partition("#")[0].strip() == "user_allow_other"
                                      for line in policy.read_text().splitlines()):
        refusal = subprocess.run([CLI, "archive", "mount", source, "--archive.fuse_allow_other=true"],
                                 env=env, capture_output=True, timeout=10)
        require(refusal.returncode > 0 and b"user_allow_other" in refusal.stderr, refusal.stderr)
        require(not base.exists(), "denied request created a mount")
    process, path = start()
    item = path / "dir/0"
    denied(lambda: item.open("wb"))
    denied(lambda: (path / "new").touch())
    denied(item.unlink)
    denied(lambda: item.rename(path / "renamed"))
    require(len(list((path / "dir").iterdir())) == 17, "directory listing")
    print("PASS private read-only mount and EROFS", flush=True)
    require(not cached(process), "eager backing allocation")
    inodes = []
    for i in range(8):
        read_block(path, i)
        new = cached(process) - set(inodes)
        require(len(new) == 1, new)
        inodes.append(new.pop())
    with item.open("rb") as f, mmap.mmap(f.fileno(), 0, access=mmap.ACCESS_READ) as data:
        require(data[-16:] == bytes(16), "mmap")
    # ext4 can immediately reuse the evicted inode for member 8. Keep
    # references in the observer only, never in the measured FUSE process.
    pins = []
    try:
        for fd in Path(f"/proc/{process.pid}/fd").iterdir():
            st = fd.stat()
            if st.st_nlink == 0 and st.st_size == BLOCK and st.st_ino in inodes:
                pins.append(os.open(fd, os.O_PATH | os.O_CLOEXEC))
        require({os.fstat(pin).st_ino for pin in pins} == set(inodes), "incomplete cache snapshot")
        read_block(path, 8)
        current = cached(process)
        require(len(current) == 8 and current.intersection(inodes) == set(inodes) - {inodes[1]},
                (inodes, current))
    finally:
        for pin in pins:
            os.close(pin)
    for i in range(9, 16):
        read_block(path, i)
        require(len(cached(process)) == 8, "cache capacity")
    require((path / "dir/empty").read_bytes() == b"", "empty member")
    print("PASS 1 GiB verified, LRU retained hot member and bounded backing", flush=True)
    second, live = start()
    process.kill()
    require(process.wait(timeout=10) == -9, "worker not killed")
    wait_gone(path)
    require(mounted(live) and path.is_dir(), "other mount lost or no stale fixture")
    print("PASS automatic unmount after SIGKILL", flush=True)
    sentinel = base / "unrelated"
    sentinel.mkdir()
    decoy = base / ".archive-00000000000000000000000000"
    decoy.symlink_to(sentinel)
    unrelated = base / "00000000000000000000000000"
    unrelated.mkdir()
    third, fresh = start()
    require(not path.exists() and not (base / (".archive-" + path.name)).exists(), "stale lease")
    require(decoy.is_symlink() and unrelated.is_dir(), "followed decoy")
    decoy.unlink()
    unrelated.rmdir()
    require(sentinel.exists() and mounted(live), "sweep damaged another session")
    for worker, directory in ((third, fresh), (second, live)):
        subprocess.run(["fusermount3", "-u", directory], check=True, timeout=10)
        require(worker.wait(timeout=10) == 0, "normal unmount")
        wait_gone(directory)
        require(not directory.exists(), "empty mount directory retained")
    require(list(base.iterdir()) == [sentinel], "leftover marker or backing")
    print("PASS stale lease removed and live session preserved")


with tempfile.TemporaryDirectory() as work:
    root = Path(work)
    base = root / "hics-fm"
    env = dict(os.environ, XDG_RUNTIME_DIR=work, HOME=work)
    source = root / "test.zip"
    children = []
    try:
        exercise()
    finally:
        for child in children:
            if child.poll() is None:
                child.kill()
                child.wait(timeout=10)
        if base.exists():
            for mount in base.iterdir():
                if mounted(mount):
                    wait_gone(mount)
