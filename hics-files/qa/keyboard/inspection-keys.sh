#!/usr/bin/env bash
# REQ-KBD-131, REQ-VIEW-112, REQ-VIEW-114.
set -euo pipefail
umask 077
[[ $# == 2 ]] || exit 2
app=$(realpath -e "$1")
preview=$(realpath -e "$(dirname "$app")/hics-fm-preview")
base=$(realpath -m "$2")
case "$(findmnt -n -T "$(dirname "$base")" -o FSTYPE)" in
    ""|tmpfs|ramfs) echo "need disk-backed output parent" >&2; exit 1 ;;
esac
mkdir "$base"
mkdir "$base"/{home,run,cache,config,data,state,storage}
chmod 1777 "$base/storage"
export TMPDIR="$base/run"
python3 -B scripts/view_profile.py "$base/config"
python3 -B - "$base/home" <<'FIXTURE'
import os
import sys
from pathlib import Path

for i in range(12):
    extension, data = (("txt", b"plain"), ("html", b"<html></html>"), ("json", b'{"v":1}'))[i % 3]
    path = Path(sys.argv[1]) / f"{i:02}.{extension}"
    path.write_bytes(data + b" " * i)
    stamp = 1704110400 + i * 86400
    os.utime(path, (stamp, stamp))
FIXTURE
g++ -std=c++17 -shared -fPIC -o "$base/probe.so" qa/keyboard/inspection-keys.cpp $(pkg-config --cflags --libs Qt6Quick Qt6Test)
sha256sum "$app" "$preview" "$base/probe.so" > "$base/inputs.sha256"
timeout 90 bwrap --die-with-parent --unshare-all --new-session --ro-bind /usr /usr --ro-bind-try /var/cache/fontconfig /var/cache/fontconfig \
    --symlink usr/lib /lib --symlink usr/lib /lib64 --ro-bind /etc /etc --proc /proc --dev /dev \
    --ro-bind "$app" /app --ro-bind "$preview" /hics-fm-preview --ro-bind "$base/probe.so" /probe.so --bind "$base" /work \
    --bind "$base/storage" /var/tmp --bind "$base/storage" /tmp --chdir /work/home \
    /usr/bin/env -i HOME=/work/home XDG_STATE_HOME=/work/state \
    XDG_CACHE_HOME=/work/cache XDG_CONFIG_HOME=/work/config XDG_DATA_HOME=/work/data XDG_RUNTIME_DIR=/work/run TMPDIR=/work/run \
    PATH=/usr/bin LANG=en_US.UTF-8 TZ=UTC HICS_FM_SIZE_UNITS=si HICS_FM_UI_LANGUAGE=en QT_QPA_PLATFORM=offscreen QT_QUICK_BACKEND=software LD_PRELOAD=/probe.so /app 9>&- \
    >"$base/inspection-keys.log" 2>&1 || { echo "inspection-keys exited $?" >&2; tail -30 "$base/inspection-keys.log" >&2; exit 1; }
if grep -E 'hics-fm-qml:|Ambiguous shortcut' "$base/inspection-keys.log" >&2; then
    exit 1
fi
grep "^PASS inspection-keys " "$base/inspection-keys.log"
