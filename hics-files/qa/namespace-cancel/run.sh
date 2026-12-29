#!/usr/bin/env bash
# REQ-UX-003. One HOME and mount namespace per actual edit and cancellation input.
set -euo pipefail
umask 077
app=$(realpath -e "$1")
out=$(realpath -m "$2")
case "$(findmnt -no FSTYPE -T "$(dirname "$out")")" in tmpfs|ramfs|"") exit 1 ;; esac
cd "$(dirname "$0")/../.."
mkdir "$out"
export TMPDIR="$out"
g++ -std=c++20 -shared -fPIC -Wall -Wextra -Werror qa/namespace-cancel/probe.cpp \
    -o "$out/probe.so" $(pkg-config --cflags --libs Qt6Quick Qt6Test) -ldl
for route in mkdir create rename; do
  for mode in button escape; do
    d="$out/$route-$mode"
    mkdir -p "$d"/{home,run,config,data,cache,state,storage}
    chmod 1777 "$d/storage"
    python3 -B scripts/view_profile.py "$d/config"
    printf 'sentinel\n' >"$d/home/origin"
    inode=$(stat -c '%d:%i' "$d/home/origin")
    timeout -k 3 45 bwrap --die-with-parent --unshare-all --new-session --cap-drop ALL \
        --ro-bind /usr /usr --ro-bind-try /var/cache/fontconfig /var/cache/fontconfig \
        --symlink usr/lib /lib --symlink usr/lib /lib64 --ro-bind /etc /etc --proc /proc --dev /dev \
        --ro-bind "$app" /app --ro-bind "$out/probe.so" /probe.so --bind "$d" /work \
        --bind "$d/storage" /var/tmp --bind "$d/storage" /tmp --chdir /work/home \
        /usr/bin/env -i HOME=/work/home MODE="$mode" ROUTE="$route" XDG_STATE_HOME=/work/state \
        XDG_CACHE_HOME=/work/cache XDG_CONFIG_HOME=/work/config XDG_DATA_HOME=/work/data \
        XDG_RUNTIME_DIR=/work/run TMPDIR=/work/run QT_SCALE_FACTOR=1 QT_FORCE_STDERR_LOGGING=1 \
        PATH=/usr/bin LANG=en_US.UTF-8 QT_QPA_PLATFORM=offscreen QT_QUICK_BACKEND=software \
        LD_PRELOAD=/probe.so /app >"$d/probe.log" 2>&1 || {
            echo "FAIL namespace $route $mode" >&2
            tail -30 "$d/probe.log" >&2
            exit 1
        }
    if grep -E 'hics-fm-qml:|Ambiguous shortcut' "$d/probe.log" >&2; then exit 1; fi
    python3 -B - "$d" "$route" "$mode" "$inode" <<'PY'
from pathlib import Path
import re
import sys
from PIL import Image

root = Path(sys.argv[1])
route, action, inode = sys.argv[2:]
lines = (root / "probe.log").read_text().splitlines()
event, = (line for line in lines if line.startswith("UX003 "))
match = re.fullmatch(rf"UX003 {route} {action} ready_ns=([0-9]+) frame_ns=([0-9]+)", event)
if not match or not 0 < int(match[1]) <= int(match[2]) <= 200_000_000:
    raise SystemExit(f"invalid namespace frame: {event}")
passed = f"PASS namespace {route} {action} held cancel retry"
if lines.count(passed) != 1 or lines.index(event) >= lines.index(passed):
    raise SystemExit(f"missing, misplaced or duplicate {passed}")
with Image.open(root / "loading.png") as image:
    image.verify()
for name in ("progress", "stop"):
    with Image.open(root / f"{name}.png") as crop:
        if crop.convert("RGB").getcolors(1) is not None:
            raise SystemExit(f"blank namespace {name} area")
home = root / "home"
expected = {"result"} if route == "rename" else {"origin", "result"}
if {p.name for p in home.iterdir()} != expected or any(p.is_symlink() for p in home.iterdir()):
    raise SystemExit("unexpected namespace result")
source = home / ("result" if route == "rename" else "origin")
info = source.stat()
if f"{info.st_dev}:{info.st_ino}" != inode or source.read_bytes() != b"sentinel\n":
    raise SystemExit("original identity or data lost")
result = home / "result"
if route == "mkdir" and (not result.is_dir() or any(result.iterdir())):
    raise SystemExit("missing empty directory")
if route == "create" and (not result.is_file() or result.read_bytes() != b""):
    raise SystemExit("missing empty file")
print(event)
print(passed)
PY
  done
done
