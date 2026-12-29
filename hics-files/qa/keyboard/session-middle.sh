#!/usr/bin/env bash
# REQ-KBD-131. Three starts sharing the same disposable profile.
set -euo pipefail
umask 077
[[ $# == 2 && -f $1 && -x $1 ]] || { echo "usage: $0 APP NEW_OUTPUT" >&2; exit 2; }
app=$(realpath -e "$1")
case "$(findmnt -n -T "$(dirname -- "$2")" -o FSTYPE)" in
    ""|tmpfs|ramfs) echo "need a disk-backed parent" >&2; exit 1 ;;
esac
mkdir -- "$2"
out=$(realpath -e "$2")
mkdir -p "$out"/{home/one/child\ folder,home/two,run,cache,config,data,state,storage}
printf cedar >"$out/home/one/child folder/payload"
printf maple >"$out/home/two/neighbor"
chmod 1777 "$out/storage"
export TMPDIR="$out/run"
python3 -B scripts/view_profile.py "$out/config"
g++ -std=c++20 -shared -fPIC -o "$out/probe.so" qa/keyboard/session-middle.cpp \
    $(pkg-config --cflags --libs Qt6Quick Qt6Test)
timeout 105 bwrap --die-with-parent --unshare-all --new-session --cap-drop ALL \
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
import subprocess

root = Path("/work")
home = root / "home"
one = home / "one"
two = home / "two"
nested = one / "child folder"
config = root / "config/hics-fm/views.json"


def verify(step, lines, snapshot):
    markers = [line for line in lines if line.startswith("READY session-middle")]
    if markers != [f"READY session-middle {step}"] or any(
            error in line for line in lines for error in
            ("hics-fm-qml:", "Ambiguous shortcut", "Binding loop", "FAIL session-middle")):
        raise RuntimeError(f"invalid probe log for {step}")
    session = json.loads(snapshot)["paneSession"]
    middle = one if step == "create" else nested
    paths = [home.as_uri(), middle.as_uri(), two.as_uri()]
    active, saved = session["tabs"]
    if (type(active) is not int or active != 1 or saved != paths
            or session["primary"] != paths[1]):
        raise RuntimeError(f"{step}: wrong paneSession {session!r}")


if config.exists():
    raise RuntimeError("expected an empty session")
for step in ("create", "enter", "cycle"):
    log = root / f"{step}.log"
    with log.open("xb") as output:
        subprocess.run(["/app"], env=dict(os.environ, LD_PRELOAD="/probe.so", SESSION_STEP=step),
                       stdout=output, stderr=subprocess.STDOUT, check=True, timeout=30)
    snapshot = config.read_bytes()
    verify(step, log.read_text(errors="replace").splitlines(), snapshot)
    if (any(p.is_symlink() for p in home.rglob("*"))
            or set(home.rglob("*")) != {one, two, nested, nested / "payload", two / "neighbor"}
            or (nested / "payload").read_bytes() != b"cedar"
            or (two / "neighbor").read_bytes() != b"maple"):
        raise RuntimeError(f"{step}: fixture changed")
    (root / f"{step}.json").write_bytes(snapshot)
    print(f"PASS keyboard session-middle {step} active=1 tabs=3", flush=True)
print("PASS keyboard session-middle restarts=2 cycle=1,2,0,1")
PY
