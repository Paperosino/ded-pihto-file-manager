#!/usr/bin/env python3
"""Start the real app with two saved window profiles and verify both windows restore."""
from pathlib import Path
import json
import os
import subprocess
import sys
import tempfile
import time

binary = Path(sys.argv[1]).resolve()
scratch = Path(os.environ.get("TMPDIR", "/var/tmp/dpfm/tmp")).resolve(strict=True)
if "tmpfs" in subprocess.check_output(
        ["findmnt", "-n", "-o", "FSTYPE", "-T", str(scratch)], text=True).split():
    raise SystemExit("disk-backed TMPDIR required")
profile = Path(tempfile.mkdtemp(prefix="window-session-", dir=scratch))
for part in ("home/A", "home/B", "config/hics-fm", "cache", "run", "data", "state"):
    (profile / part).mkdir(parents=True, mode=0o700)
(profile / "home/A/name.txt").touch()
(profile / "home/B/name.txt").touch()
a, b = (profile / "home/A").as_uri(), (profile / "home/B").as_uri()
config = profile / "config/hics-fm"
primary = {
    "version": 1,
    "paneSession": {"primary": a, "tabs": [0, [a, b]], "tab_views": [["icons", 4], ["list", 1]]},
    "views": {},
}
second = {
    "version": 1,
    "paneSession": {"primary": b, "tabs": [1, [b, a]], "tab_views": [["list", 1], ["icons", 4]]},
    "views": {},
}
(config / "views.json").write_text(json.dumps(primary))
(config / "views-1.json").write_text(json.dumps(second))
env = dict(
    HOME=str(profile / "home"), XDG_CONFIG_HOME=str(profile / "config"),
    XDG_CACHE_HOME=str(profile / "cache"), XDG_DATA_HOME=str(profile / "data"),
    XDG_STATE_HOME=str(profile / "state"), XDG_RUNTIME_DIR=str(profile / "run"),
    TMPDIR=str(scratch), PATH="/usr/bin", LANG="ru_RU.UTF-8",
    QT_QPA_PLATFORM="offscreen", QT_QUICK_BACKEND="software",
    DBUS_SESSION_BUS_ADDRESS="unix:path=/nonexistent-hics-fm-test-bus",
)
parent = subprocess.Popen([str(binary)], env=env, cwd=profile / "home",
                          stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL,
                          start_new_session=True)
children = []
try:
    def window_pids():
        result = []
        for entry in Path("/proc").iterdir():
            if not entry.name.isdigit():
                continue
            try:
                cmd = (entry / "cmdline").read_bytes().replace(b"\0", b" ").decode(errors="ignore")
            except OSError:
                continue
            if str(binary) in cmd and "--new-window" in cmd:
                result.append(int(entry.name))
        return result
    initial = set(window_pids())
    deadline = time.monotonic() + 20
    while time.monotonic() < deadline:
        if parent.poll() is not None:
            raise RuntimeError(f"primary exited early: {parent.returncode}")
        extra = [pid for pid in window_pids() if pid not in initial]
        children = extra
        if extra:
            break
        time.sleep(0.05)
    else:
        raise TimeoutError("restored second window process did not start")
    time.sleep(1)
    if not any(Path(f"/proc/{pid}/cmdline").exists() for pid in children):
        raise RuntimeError("restored second window exited")
    print("PASS window session extra window restored")
finally:
    for pid in [parent.pid] + [int(pid) for pid in children]:
        try:
            os.killpg(pid, 9)
        except OSError:
            try:
                os.kill(pid, 9)
            except OSError:
                pass
    parent.wait(timeout=5)
