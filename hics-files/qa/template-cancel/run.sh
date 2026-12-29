#!/usr/bin/env bash
# REQ-UX-003: one isolated home per action, no user templates.
set -euo pipefail
umask 077
app=$(realpath -e "$1")
out=$(realpath -m "$2")
case "$(findmnt -no FSTYPE -T "$(dirname "$out")")" in tmpfs|ramfs|"") exit 1 ;; esac
cd "$(dirname "$0")/../.."
mkdir "$out"
export TMPDIR="$out"
g++ -std=c++20 -shared -fPIC -Wall -Wextra -Werror qa/template-cancel/probe.cpp \
    -o "$out/probe.so" $(pkg-config --cflags --libs Qt6Quick Qt6Test) -ldl
for mode in button escape; do
    d="$out/$mode"
    mkdir -p "$d"/{home/Previous,home/Current,run,config,data,cache,state,storage}
    chmod 1777 "$d/storage"
    python3 -B scripts/view_profile.py "$d/config"
    printf '%s\n' 'XDG_TEMPLATES_DIR="$HOME/Previous"' >"$d/config/user-dirs.dirs"
    printf '%s\n' 'XDG_TEMPLATES_DIR="$HOME/Current"' >"$d/next.dirs"
    printf 'Old\n' >"$d/home/Previous/Previous.md"
    printf 'Original\n' >"$d/home/Current/Note.md"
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
match = re.fullmatch(rf"UX003 templates {action} ready_ns=([0-9]+) frame_ns=([0-9]+)", event)
if not match or not 0 < int(match[1]) <= int(match[2]) <= 200_000_000:
    raise SystemExit(f"invalid template frame: {event}")
passed = f"PASS template {action} cancel and retry"
if lines.count(passed) != 1:
    raise SystemExit(f"missing or duplicate {passed}")
with Image.open(root / "loading.png") as image:
    image.verify()
with Image.open(root / "progress.png") as progress:
    if progress.convert("RGB").getcolors(1) is not None:
        raise SystemExit("blank template loading area")
if (root / "config/user-dirs.dirs").read_bytes() != b'XDG_TEMPLATES_DIR="$HOME/Current"\n':
    raise SystemExit("missing profile change")
home = root / "home"
if {p.relative_to(home).as_posix() for p in home.rglob("*")} != {
    "Previous", "Previous/Previous.md", "Current", "Current/Note.md"
}:
    raise SystemExit("unexpected home changes")
if (home / "Previous/Previous.md").read_bytes() != b"Old\n":
    raise SystemExit("previous template changed")
if (home / "Current/Note.md").read_bytes() != b"Original\n":
    raise SystemExit("template changed")
print(event)
print(passed)
PY
done
