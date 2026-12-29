#!/usr/bin/env bash
# REQ-UX-003. Stop a real batch after first staging, before the next rename.
set -euo pipefail
umask 077
app=$(realpath -e "$1")
out=$(realpath -m "$2")
case "$(findmnt -no FSTYPE -T "$(dirname "$out")")" in tmpfs|ramfs|"") exit 1 ;; esac
cd "$(dirname "$0")/../.."
mkdir "$out"
export TMPDIR="$out"
g++ -std=c++20 -shared -fPIC -Wall -Wextra -Werror qa/batch-cancel/probe.cpp \
    -o "$out/probe.so" $(pkg-config --cflags --libs Qt6Quick Qt6Test) -ldl
d="$out/button"
mkdir -p "$d"/{home,run,config,data,cache,state,storage}
chmod 1777 "$d/storage"
python3 -B scripts/view_profile.py "$d/config"
printf 'first\n' >"$d/home/a.txt"
printf 'second\n' >"$d/home/b.txt"
touch -d @1700000000 "$d/home/a.txt"
touch -d @1700000010 "$d/home/b.txt"
stat -c '%d:%i' "$d/home/"{a,b}.txt >"$d/before"
timeout -k 3 45 bwrap --die-with-parent --unshare-all --new-session --cap-drop ALL \
    --ro-bind /usr /usr --ro-bind-try /var/cache/fontconfig /var/cache/fontconfig \
    --symlink usr/lib /lib --symlink usr/lib /lib64 --ro-bind /etc /etc --proc /proc --dev /dev \
    --ro-bind "$app" /app --ro-bind "$out/probe.so" /probe.so --bind "$d" /work \
    --bind "$d/storage" /var/tmp --bind "$d/storage" /tmp --chdir /work/home \
    /usr/bin/env -i HOME=/work/home XDG_STATE_HOME=/work/state XDG_CACHE_HOME=/work/cache \
    XDG_CONFIG_HOME=/work/config XDG_DATA_HOME=/work/data XDG_RUNTIME_DIR=/work/run TMPDIR=/work/run \
    QT_SCALE_FACTOR=1 QT_FORCE_STDERR_LOGGING=1 PATH=/usr/bin LANG=en_US.UTF-8 QT_QPA_PLATFORM=offscreen \
    QT_QUICK_BACKEND=software LD_PRELOAD=/probe.so /app >"$d/probe.log" 2>&1 || {
        tail -30 "$d/probe.log" >&2
        exit 1
    }
if grep -E 'hics-fm-qml:|Ambiguous shortcut' "$d/probe.log" >&2; then exit 1; fi
stat -c '%d:%i' "$d/home/"{a,b}.txt | cmp - "$d/before"
python3 -B - "$d" <<'PY'
from pathlib import Path
import re
import sys
from PIL import Image

root = Path(sys.argv[1])
lines = (root / "probe.log").read_text().splitlines()
event, = (line for line in lines if line.startswith("UX003 "))
match = re.fullmatch(r"UX003 batch-apply button ready_ns=([0-9]+) frame_ns=([0-9]+)", event)
if not match or not 0 < int(match[1]) <= int(match[2]) <= 200_000_000:
    raise SystemExit(f"invalid batch frame: {event}")
passed = "PASS batch apply button staged=1 restored=1 published=0"
if lines.count(passed) != 1 or lines.index(event) >= lines.index(passed):
    raise SystemExit(f"missing, misplaced or duplicate {passed}")
with Image.open(root / "loading.png") as image:
    image.verify()
for name in ("progress", "stop"):
    with Image.open(root / f"{name}.png") as crop:
        if crop.convert("RGB").getcolors(1) is not None:
            raise SystemExit(f"blank batch {name} area")
home = root / "home"
if {p.name for p in home.iterdir()} != {"a.txt", "b.txt"} or any(p.is_symlink() for p in home.iterdir()):
    raise SystemExit("unexpected names or staging remnants after rollback")
if (home / "a.txt").read_bytes() != b"first\n" or (home / "b.txt").read_bytes() != b"second\n":
    raise SystemExit("original bytes lost")
print(event)
print(passed)
PY
