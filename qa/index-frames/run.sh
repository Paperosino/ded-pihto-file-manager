#!/usr/bin/env bash
set -euo pipefail
binary=$(realpath "$1")
d=$(realpath -m "$2")
umask 077
mkdir "$d"
mkdir "$d"/{home,run,config,data,cache,scope}
g++ -shared -fPIC -o "$d/probe.so" qa/index-frames/probe.cpp $(pkg-config --cflags --libs Qt6Quick Qt6Test)
python3 - "$d/scope" <<'PY'
from pathlib import Path
import sys
root = Path(sys.argv[1])
for i in range(10000):
    (root / f"document-{i}.txt").touch()
(root / "needle.txt").touch()
PY
cat >"$d/home/test.hicsquery" <<QUERY
[[search]]
id="fixture"
name="Index timing"
scope="subtree:$d/scope"
query="needle"
icon="folder"
show_in_places=false
QUERY
cd "$d/home"
timeout 70 env -i HOME="$PWD" XDG_CONFIG_HOME="$d/config" XDG_CACHE_HOME="$d/cache" \
    XDG_DATA_HOME="$d/data" XDG_RUNTIME_DIR="$d/run" TMPDIR="$d/run" PATH=/usr/bin LANG=ru_RU.UTF-8 \
    QT_QPA_PLATFORM=offscreen QT_QUICK_BACKEND=software LD_PRELOAD="$d/probe.so" "$binary"
