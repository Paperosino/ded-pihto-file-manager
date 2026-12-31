#!/usr/bin/env bash
set -euo pipefail
umask 077
app=$(realpath -e "$1")
d=$(realpath -m "$2")
mkdir "$d"
mkdir "$d"/{home,run,config,data,cache,local,right,nas,state,storage}
touch "$d/local/left.txt" "$d/right/right.txt" "$d/home/home.txt"
python3 -B scripts/view_profile.py "$d/config"
TMPDIR="$d/run" g++ -std=c++20 -shared -fPIC -o "$d/probe.so" qa/experience/workspaces.cpp $(pkg-config --cflags --libs Qt6Quick Qt6Test)
timeout 75 bwrap --die-with-parent --unshare-all --new-session --cap-drop ALL \
    --ro-bind /usr /usr --ro-bind-try /var/cache/fontconfig /var/cache/fontconfig \
    --symlink usr/lib /lib --symlink usr/lib /lib64 --ro-bind /etc /etc --proc /proc --dev /dev \
    --ro-bind "$app" /app --ro-bind "$d/probe.so" /probe.so --bind "$d" /work \
    --bind "$d/storage" /var/tmp --bind "$d/storage" /tmp --chdir /work/home \
    /usr/bin/env -i HOME=/work/home XDG_STATE_HOME=/work/state XDG_CACHE_HOME=/work/cache \
    XDG_CONFIG_HOME=/work/config XDG_DATA_HOME=/work/data XDG_RUNTIME_DIR=/work/run \
    TMPDIR=/work/run PATH=/usr/bin LANG=ru_RU.UTF-8 QT_QPA_PLATFORM=offscreen \
    LD_PRELOAD=/probe.so HICS_FM_DISABLE_IO_URING=1 QT_QUICK_BACKEND=software /app 9>&- >"$d/test.log" 2>&1 || { tail -14 "$d/test.log"; exit 1; }
grep -F 'PASS workspace separate child and original' "$d/test.log"
if grep -E 'hics-fm-qml:|Binding loop|TypeError:|ReferenceError:' "$d/test.log"; then exit 1; fi
python3 -B - "$d" <<'PY'
import json,sys
from pathlib import Path
d = Path(sys.argv[1])
rows = json.loads((d/"config/hics-fm/workspaces.json").read_text())
assert list(rows)==["Проект"]
row = rows["Проект"]
assert row["paths"]==["file:///work/home","file:///work/nas","file:///work/local"], row
assert row["active"]==2 and row["split"]=="file:///work/right" and row["secondary"]
assert row["views"][2]==["icons",40] and row["right"]==["list",1],row
assert (d/"child-ok").read_text().startswith("views-")
PY
