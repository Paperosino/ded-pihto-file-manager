#!/usr/bin/env bash
# REQ-KBD-131 / NAV-105. Both launches share only the disposable profile.
set -euo pipefail
umask 077
[[ $# == 2 && -f $1 && -x $1 ]] || { echo "usage: $0 APP NEW_OUTPUT" >&2; exit 2; }
app=$(realpath -e "$1")
case "$(findmnt -n -T "$(dirname -- "$2")" -o FSTYPE)" in
    ""|tmpfs|ramfs) echo "need a disk-backed parent" >&2; exit 1 ;;
esac
mkdir -- "$2"
out=$(realpath -e "$2")
mkdir -p "$out"/{home/left,home/right,run,cache,config,data,state,storage}
touch "$out/home/left/first" "$out/home/right/second"
chmod 1777 "$out/storage"
export TMPDIR="$out/run"
python3 -B scripts/view_profile.py "$out/config"
g++ -std=c++20 -shared -fPIC -o "$out/probe.so" qa/keyboard/session-keys.cpp \
    $(pkg-config --cflags --libs Qt6Quick Qt6Test)
timeout 75 bwrap --die-with-parent --unshare-all --new-session --cap-drop ALL \
    --ro-bind /usr /usr --ro-bind-try /var/cache/fontconfig /var/cache/fontconfig \
    --symlink usr/lib /lib --symlink usr/lib /lib64 --ro-bind /etc /etc --proc /proc --dev /dev \
    --ro-bind "$app" /app --ro-bind "$out/probe.so" /probe.so --bind "$out" /work \
    --bind "$out/storage" /var/tmp --bind "$out/storage" /tmp --chdir /work/home \
    /usr/bin/env -i HOME=/work/home XDG_STATE_HOME=/work/state XDG_CACHE_HOME=/work/cache \
    XDG_CONFIG_HOME=/work/config XDG_DATA_HOME=/work/data XDG_RUNTIME_DIR=/work/run \
    TMPDIR=/work/run PATH=/usr/bin LANG=en_US.UTF-8 QT_QPA_PLATFORM=offscreen \
    QT_QUICK_BACKEND=software python3 -B - 9>&- <<'PY'
import json
import os
from pathlib import Path
import signal
import subprocess
import time

env = dict(os.environ, LD_PRELOAD="/probe.so")
config = Path("/work/config/hics-fm/views.json")
home = Path.home().as_uri()
left, right = home + "/left", home + "/right"


def verified(log, marker):
    lines = log.read_text(errors="replace").splitlines()
    if any("hics-fm-qml:" in line or "Ambiguous shortcut" in line for line in lines):
        raise RuntimeError(f"QML error in {log}")
    return lines.count(marker) == 1


initial = Path("/work/initial.log")
with initial.open("xb") as log, subprocess.Popen(
        ["/app"], env=env, stdout=log, stderr=subprocess.STDOUT) as child:
    try:
        deadline = time.monotonic() + 35
        while time.monotonic() < deadline:
            if child.poll() is not None:
                raise RuntimeError(f"premature exit {child.returncode}")
            if verified(initial, "READY session-keys") and config.exists():
                snapshot = config.read_bytes()
                session = json.loads(snapshot).get("paneSession", {})
                if (session.get("primary") == left and session.get("split") == right
                        and session.get("tabs") == [1, [home, left]]
                        and session.get("primary_percent") == 60):
                    Path("/work/checkpoint.json").write_bytes(snapshot)
                    break
            time.sleep(0.05)
        else:
            raise TimeoutError("no complete session checkpoint")
    finally:
        child.kill()
        child.wait(timeout=5)
    if child.returncode != -signal.SIGKILL:
        raise RuntimeError("expected SIGKILL")

restart = Path("/work/restart.log")
with restart.open("xb") as log:
    subprocess.run(["/app", "--new-window"], env=env, stdout=log,
                   stderr=subprocess.STDOUT, timeout=30, check=True)
if not verified(restart, "RESTORED session-keys"):
    raise RuntimeError("missing first-instance restore receipt")
print("PASS keyboard session-keys SIGKILL --new-window tabs=2 active=1 split=left,right divider=60 F6 cycle")
PY
