#!/usr/bin/env bash
# REQ-KBD-131 §8.2.5. Run from hics-files with a fresh disk-backed directory.
set -euo pipefail
umask 077
app=$(realpath -e "$1")
worker=$(realpath -e "$(dirname "$app")/hics-fm-preview")
base=$(realpath -m "$2")
case "$(findmnt -n -T "$(dirname "$base")" -o FSTYPE)" in
    ""|tmpfs|ramfs) echo "need a disk-backed parent" >&2; exit 1 ;;
esac
mkdir "$base"
export TMPDIR="$base"
g++ -std=c++17 -shared -fPIC -o "$base/probe.so" qa/keyboard/search-extended.cpp \
    $(pkg-config --cflags --libs Qt6Quick Qt6Test)
modes=(empty range rating image content)
if [[ $# == 3 ]]; then
    case "$3" in
        empty|range|rating|image|jpeg|content) modes=("$3") ;;
        *) echo "unknown case" >&2; exit 2 ;;
    esac
fi
for mode in "${modes[@]}"; do
    root="$base/$mode"
    mkdir "$root" "$root"/{home,run,cache,config,data,state,storage}
    python3 -B scripts/view_profile.py "$root/config" --name-order
    if [[ $mode == content ]]; then
        printf '\n[search.index]\nenabled = false\n' >> "$root/config/hics-fm/config.toml"
    fi
    if [[ $mode == jpeg ]]; then
        python3 -B - "$root/home/a.jpg" <<'PY'
import sys
from PIL import Image

photo = Image.new("RGB", (4000, 3000), (12, 234, 25))
photo.paste((233, 18, 19), (0, 0, 2000, 3000))
photo.save(sys.argv[1], quality=90)
PY
    elif [[ $mode == image ]]; then
        python3 -B - "$root/home/a.png" <<'PY'
import struct
import sys
import zlib
from pathlib import Path

def chunk(tag, data):
    return struct.pack(">I", len(data)) + tag + data + struct.pack(">I", zlib.crc32(tag + data))

header = struct.pack(">IIBBBBB", 320, 180, 8, 2, 0, 0, 0)
scan = bytes([0]) + bytes([12, 234, 25]) * 320
Path(sys.argv[1]).write_bytes(b"\x89PNG\r\n\x1a\n" + chunk(b"IHDR", header)
    + chunk(b"IDAT", zlib.compress(scan * 180)) + chunk(b"IEND", b""))
PY
    else
        printf 'tiny' > "$root/home/a.txt"
        if [[ $mode == range ]]; then
            printf 'sixteen-byte-doc' > "$root/home/b.txt"
        fi
    fi
    timeout 90 bwrap --die-with-parent --unshare-all --new-session --ro-bind /usr /usr \
        --ro-bind-try /var/cache/fontconfig /var/cache/fontconfig --symlink usr/lib /lib \
        --symlink usr/lib /lib64 --ro-bind /etc /etc --proc /proc --dev /dev \
        --ro-bind "$app" /app --ro-bind "$worker" /hics-fm-preview \
        --ro-bind "$base/probe.so" /probe.so --bind "$root" /work \
        --bind "$root/storage" /var/tmp --bind "$root/storage" /tmp --chdir /work/home \
        /usr/bin/env -i HOME=/work/home CASE="$mode" XDG_STATE_HOME=/work/state \
        XDG_CACHE_HOME=/work/cache XDG_CONFIG_HOME=/work/config XDG_DATA_HOME=/work/data \
        XDG_RUNTIME_DIR=/work/run TMPDIR=/work/run PATH=/usr/bin LANG=en_US.UTF-8 \
        QT_QPA_PLATFORM=offscreen QT_QUICK_BACKEND=software LD_PRELOAD=/probe.so /app 9>&- \
        > "$root/probe.log" 2>&1 || { echo "$mode exited $?" >&2; tail -30 "$root/probe.log" >&2; exit 1; }
    if grep -E 'hics-fm-qml:|Ambiguous shortcut|Object or context destroyed during incubation' "$root/probe.log" >&2; then
        exit 1
    fi
    if [[ $mode == rating ]]; then
        python3 -B - "$root/home/a.txt" <<'PY'
import os
import sys
if os.getxattr(sys.argv[1], "user.hics.rating") != b"4":
    raise SystemExit("rating did not persist")
PY
    fi
    if [[ $mode == jpeg ]]; then
        for surface in panel modal; do
            test -s "$root/$surface.png"
            grep -Ex "JPEG 4000x3000 $surface frame_ms=[0-9]+" "$root/probe.log"
        done
    fi
    grep -Fx "PASS extended $mode" "$root/probe.log"
done
