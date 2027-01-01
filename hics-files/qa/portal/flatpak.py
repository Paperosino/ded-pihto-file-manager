"""Install the exact test binary offline. Never export to the user's desktop."""
import os
from pathlib import Path
import select
import subprocess
import time
import sys
import tempfile

if sys.argv[3:] not in ([], ["--keyboard"]):
    raise SystemExit("expected optional --keyboard")
keyboard = bool(sys.argv[3:])
os.umask(0o077)
binary = Path(sys.argv[1]).resolve(strict=True)
base = Path(sys.argv[2]).resolve()
qa = Path(__file__).resolve().parent
base.mkdir()
with tempfile.TemporaryDirectory(dir=base, prefix="install-") as scratch:
    root = Path(scratch)
    dirs = dict(HOME="home", XDG_RUNTIME_DIR="run", XDG_CONFIG_HOME="config",
                XDG_CACHE_HOME="cache", XDG_STATE_HOME="state", XDG_DATA_HOME="data")
    env = {key: root / name for key, name in dirs.items()}
    for path in env.values():
        path.mkdir()
    env.update(FLATPAK_USER_DIR=root/"user", TMPDIR=root/"run", PATH="/usr/bin",
               LANG="ru_RU.UTF-8", PORTAL_MODE="documents", INSTALLED_TEST="1")
    try:
        command = ["bash", qa/"package-test.sh", binary, qa]
        if keyboard:
            command.append("keyboard")
        subprocess.run(command, env=env, cwd=root, check=True)
    finally:
        # The private session may exit just before GVfs detaches its FUSE mount.
        # Wait for the kernel notification before TemporaryDirectory walks run/.
        with open("/proc/self/mountinfo", "rb") as mounts:
            events = select.poll()
            events.register(mounts, select.POLLPRI)
            deadline = time.monotonic() + 5
            prefix = os.fsencode(root / "run").replace(b" ", b"\\040") + b"/"
            while True:
                mounts.seek(0)
                if not any(row.split()[4].startswith(prefix) for row in mounts):
                    break
                remaining = deadline - time.monotonic()
                if remaining <= 0:
                    raise RuntimeError("private portal mount still active")
                events.poll(max(1, int(remaining * 1000)))
        for name in ("menu.png", "properties.png", "copy.png", "stalled.png", "empty.png",
                     "hidden.png", "keyboard-command.png"):
            frame = root/"home/.var/app/org.hics.Files/data/markers"/name
            if frame.is_file() and not frame.is_symlink():
                frame.replace(base/name)
if not (base/"copy.png").is_file():
    raise RuntimeError("missing private copy frame")

if keyboard:
    for frame in ("keyboard-command.png", "properties.png", "copy.png"):
        if (base/frame).read_bytes()[:8] != b"\x89PNG\r\n\x1a\n":
            raise RuntimeError("invalid keyboard frame: " + frame)
    print("PASS keyboard Documents chooser OpenFile read-only fd")
    print("PASS keyboard Documents Alt+Return name and size")
    print("PASS keyboard Documents copyTo independent copy after revoke")
