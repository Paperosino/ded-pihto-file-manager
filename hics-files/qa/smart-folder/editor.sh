#!/usr/bin/env bash
set -euo pipefail
umask 077
app=$(realpath -e "$1")
d=$(realpath -m "$2")
mkdir "$d"
mkdir "$d"/{home,run,config,data,cache,scope,state}
python3 -B scripts/view_profile.py "$d/config"
TMPDIR="$d/run" g++ -std=c++20 -shared -fPIC -o "$d/probe.so" qa/smart-folder/editor.cpp $(pkg-config --cflags --libs Qt6Quick Qt6Test)
printf 'original\n' >"$d/home/needle.txt"
printf 'preserve\n' >"$d/scope/other.txt"
cd "$d/home"
for step in create restart; do
    timeout 45 env -i HOME="$PWD" XDG_CONFIG_HOME="$d/config" XDG_CACHE_HOME="$d/cache" \
        XDG_DATA_HOME="$d/data" XDG_STATE_HOME="$d/state" XDG_RUNTIME_DIR="$d/run" TMPDIR="$d/run" PATH=/usr/bin LANG=ru_RU.UTF-8 \
        QT_QPA_PLATFORM=offscreen QT_QUICK_BACKEND=software LD_PRELOAD="$d/probe.so" D="$d" STEP="$step" "$app" >"$d/$step.log" 2>&1 || { tail -18 "$d/$step.log"; exit 1; }
    grep -Fx "PASS smart folder editor $step" "$d/$step.log"
    if grep -E 'hics-fm-qml:|Binding loop|TypeError:|ReferenceError:' "$d/$step.log"; then exit 1; fi
    python3 -B - "$d" "$step" <<'PY'
from pathlib import Path
import sys, tomllib
base = Path(sys.argv[1])
rows = tomllib.loads((base/"config/hics-fm/searches.toml").read_text())["search"]
assert [(r["name"], r["show_in_places"]) for r in rows] == ([("Private",False), ("Copy",True)] if sys.argv[2]=="create" else [("Copy",True)])
assert all(r["query"]=="other" and r["scope"]=="subtree:"+str(base/"scope") for r in rows)
assert (base/"home/needle.txt").read_bytes()==b"original\n"
assert (base/"scope/other.txt").read_bytes()==b"preserve\n"
PY
done
