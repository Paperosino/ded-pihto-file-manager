#!/usr/bin/env bash
# Exercise the packaged worker dispatcher, not the storage example. No builds.
set -euo pipefail
umask 077
app=$(realpath -e "${1:?usage: test-mount-probe-app.sh /path/to/hics-fm-app}")
[[ -x $app && -f $app && $EUID -ne 0 ]]
case "$(findmnt -no FSTYPE -T /var/tmp)" in tmpfs|ramfs|"") exit 1 ;; esac
# Mount only inside a private user and mount namespace, even with no_new_privs.
exec unshare --user --map-current-user --keep-caps --mount --propagation private python3 -IB - "$app" <<'PY'
import os
from pathlib import Path
import signal
import subprocess as sp
import sys
import tempfile
import time

def interrupt(signum, frame):
    raise SystemExit(128 + signum)

def mount_id(directory):
    for line in Path("/proc/self/mountinfo").read_bytes().splitlines():
        if line.split()[4] == bytes(directory):
            if line.split(b" - ", 1)[1].split()[0] != b"fuse.rofiles":
                raise SystemExit("unexpected filesystem on test mount")
            return line.split()[0].decode()
    return None

def check(label, mid, expected, *, fds=(), parent=None):
    command = [sys.argv[1], "--hics-mounted-read-probe", mid,
               str(os.getpid() if parent is None else parent)]
    result = sp.run(command, cwd="/", env={}, pass_fds=fds, stdin=sp.DEVNULL,
                    stdout=sp.DEVNULL, stderr=sp.PIPE, timeout=8, check=False)
    if result.returncode != expected:
        raise SystemExit(f"{label}: expected {expected}, got {result.returncode}: "
                         f"{result.stderr[:512]!r}")
    print(f"PASS mounted app probe {label} exit={expected}")

signal.signal(signal.SIGTERM, interrupt)
signal.signal(signal.SIGHUP, interrupt)
# Never recursively delete a mountpoint, even after an unsuccessful unmount.
base = Path(tempfile.mkdtemp(prefix="hics-mount-app-", dir="/var/tmp"))
source, mount = base / "source", base / "mount"
payload = source / "sentinel"
daemon = None
try:
    source.mkdir()
    mount.mkdir()
    payload.write_bytes(b"fixture")
    daemon = sp.Popen(["rofiles-fuse", str(source), str(mount), "-f", "-o", "subtype=rofiles"],
                      stdin=sp.DEVNULL)
    deadline = time.monotonic() + 5
    while (mid := mount_id(mount)) is None:
        if daemon.poll() is not None or time.monotonic() >= deadline:
            raise SystemExit("rofiles-fuse did not mount")
        time.sleep(0.02)
    check("opened", mid, 40)
    check("unknown-id", "18446744073709551615", 41)
    check("malformed-id", "invalid", 46)
    check("wrong-parent", mid, 46, parent=os.getppid())
    with payload.open("rb") as inherited:
        check("inherited-fd", mid, 46, fds=(inherited.fileno(),))
    check("opened-after-refusals", mid, 40)
finally:
    if daemon is not None:
        try:
            if mount_id(mount) is not None:
                sp.run(["fusermount3", "-u", str(mount)], timeout=5, check=True)
        finally:
            if daemon.poll() is None:
                daemon.terminate()
            try:
                daemon.wait(timeout=3)
            except sp.TimeoutExpired:
                daemon.kill()
                daemon.wait(timeout=3)
    payload.unlink(missing_ok=True)
    for path in (mount, source, base):
        if path.exists():
            path.rmdir()
PY
