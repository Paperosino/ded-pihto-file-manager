#!/usr/bin/env bash
# REQ-UX-003: one isolated home per action, no user history.
set -euo pipefail
umask 077
app=$(realpath -e "$1")
out=$(realpath -m "$2")
case "$(findmnt -no FSTYPE -T "$(dirname "$out")")" in tmpfs|ramfs|"") exit 1 ;; esac
cd "$(dirname "$0")/../.."
mkdir "$out"
sha256sum -- "$app" >"$out/app.sha256"
export TMPDIR="$out"
g++ -std=c++20 -shared -fPIC -Wall -Wextra -Werror qa/recent-progress/probe.cpp \
    -o "$out/probe.so" $(pkg-config --cflags --libs Qt6Quick Qt6Test) -ldl
for mode in button escape; do
    d="$out/$mode"
    mkdir -p "$d"/{home,run,config,data,cache,state,storage}
    chmod 1777 "$d/storage"
    python3 -B scripts/view_profile.py "$d/config"
    for name in Previous Current; do
        printf '%s\n' "$name" >"$d/home/$name.txt"
        printf '<xbel><bookmark href="file:///work/home/%s.txt"/></xbel>\n' "$name" >"$d/$name.xbel"
    done
    mv "$d/Previous.xbel" "$d/data/recently-used.xbel"
    cp "$d/Current.xbel" "$d/next.xbel"
    timeout -k 3 45 bwrap --die-with-parent --unshare-all --new-session --cap-drop ALL \
        --ro-bind /usr /usr --ro-bind-try /var/cache/fontconfig /var/cache/fontconfig \
        --symlink usr/lib /lib --symlink usr/lib /lib64 --ro-bind /etc /etc --proc /proc --dev /dev \
        --ro-bind "$app" /app --ro-bind "$out/probe.so" /probe.so --bind "$d" /work \
        --bind "$d/storage" /var/tmp --bind "$d/storage" /tmp --chdir /work/home \
        /usr/bin/env -i HOME=/work/home MODE="$mode" XDG_STATE_HOME=/work/state XDG_CACHE_HOME=/work/cache \
        XDG_CONFIG_HOME=/work/config XDG_DATA_HOME=/work/data XDG_RUNTIME_DIR=/work/run TMPDIR=/work/run \
        QT_SCALE_FACTOR=1 QT_FORCE_STDERR_LOGGING=1 PATH=/usr/bin LANG=en_US.UTF-8 QT_QPA_PLATFORM=offscreen \
        QT_QUICK_BACKEND=software LD_PRELOAD=/probe.so /app >"$d/probe.log" 2>&1 || {
            tail -30 "$d/probe.log" >&2
            exit 1
        }
    if grep -E 'hics-fm-qml:|Ambiguous shortcut' "$d/probe.log" >&2; then exit 1; fi
    python3 -B - "$d" "$mode" <<'PY'
from pathlib import Path
import re
import sys
from PIL import Image

root, action = Path(sys.argv[1]), sys.argv[2]
lines = (root / "probe.log").read_text().splitlines()
event, = (line for line in lines if line.startswith("UX003 "))
match = re.fullmatch(rf"UX003 recent {action} ready_ns=([0-9]+) frame_ns=([0-9]+)", event)
if not match or not 0 < int(match[1]) <= int(match[2]) <= 200_000_000:
    raise SystemExit(f"invalid recent frame: {event}")
passed = f"PASS recent {action} cancel and retry"
if [line for line in lines if line.startswith(("UX003 ", "PASS recent "))] != [event, passed]:
    raise SystemExit(f"invalid sequence for {passed}")
for name in ("loading.png", "retry.png"):
    with Image.open(root / name) as image:
        image.verify()
with Image.open(root / "progress.png") as progress:
    if progress.convert("RGB").getcolors(1) is not None:
        raise SystemExit("blank recent loading area")
if (root / "data/recently-used.xbel").read_bytes() != (root / "Current.xbel").read_bytes():
    raise SystemExit("unexpected XBEL after retry")
home = root / "home"
if {p.name: p.read_bytes() for p in home.iterdir()} != {
    "Previous.txt": b"Previous\n", "Current.txt": b"Current\n"
}:
    raise SystemExit("unexpected changes in home")
print(event)
print(passed)
PY
done
sha256sum --check --status "$out/app.sha256"
