#!/usr/bin/env bash
# REQ-API-121. Install only the public example, then try the next major version.
set -euo pipefail
umask 077
binary=$(realpath "$1")
base=$(realpath -m "$2")
mkdir "$base"
mkdir "$base/tmp"
export TMPDIR="$base/tmp"
g++ -shared -fPIC -o "$base/probe.so" qa/table-view/probe.cpp $(pkg-config --cflags --libs Qt6Quick Qt6Test)
modes=(supported incompatible)
if [[ ${3:-} == --keyboard ]]; then modes=(keyboard); fi
for mode in "${modes[@]}"; do
    d="$base/$mode"
    mkdir -p "$d"/{home,run,cache,config/hics-files/views,data,state,storage}
    chmod 1777 "$d/storage"
    python3 -B scripts/view_profile.py "$d/config"
    printf 'sample\n' >"$d/home/a.txt"
    manifest="$d/config/hics-files/views/table.json"
    cp examples/table-view/table.json "$manifest"
    if [[ $mode == incompatible ]]; then
        python3 -B - "$manifest" <<'PY'
import json
from pathlib import Path
import sys
path = Path(sys.argv[1])
table = json.loads(path.read_bytes())
table["api"] = "2.0.0"
path.write_text(json.dumps(table))
PY
    fi
    timeout 70 bwrap --die-with-parent --unshare-all --new-session --ro-bind /usr /usr \
        --symlink usr/lib /lib --symlink usr/lib /lib64 --ro-bind /etc /etc --proc /proc --dev /dev \
        --ro-bind "$binary" /app --ro-bind "$base/probe.so" /probe.so --bind "$d" /work \
        --bind "$d/storage" /var/tmp --bind "$d/storage" /tmp --chdir /work/home \
        /usr/bin/env -i HOME=/work/home CASE="$mode" XDG_STATE_HOME=/work/state \
        XDG_CACHE_HOME=/work/cache XDG_CONFIG_HOME=/work/config XDG_DATA_HOME=/work/data XDG_RUNTIME_DIR=/work/run TMPDIR=/work/run \
        PATH=/usr/bin LANG=ru_RU.UTF-8 QT_QPA_PLATFORM=offscreen QT_QUICK_BACKEND=software LD_PRELOAD=/probe.so /app \
        >"$d/application.log" 2>&1 || { tail -20 "$d/application.log" >&2; exit 1; }
    if grep 'hics-fm-qml:' "$d/application.log" >&2; then
        exit 1
    fi
    test -s "$d/list.png"
    test -s "$d/menu.png"
    if [[ $mode == keyboard ]]; then
        test -s "$d/table.png"
        grep -Fx 'PASS keyboard external table menu selection and focus' "$d/application.log"
    elif [[ $mode == supported ]]; then
        test -s "$d/table.png"
        echo 'PASS GUI external table columns and keyboard selection'
    else
        echo 'PASS GUI incompatible table hidden and built-in list available'
    fi
done
