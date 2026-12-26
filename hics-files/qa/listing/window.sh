#!/usr/bin/env bash
set -euo pipefail
umask 077
app=$(realpath "$1")
out=$(realpath -m "$2")
mkdir "$out"
g++ -std=c++20 -Wall -Wextra -Werror -shared -fPIC -o "$out/probe.so" qa/listing/window.cpp $(pkg-config --cflags --libs Qt6Quick)
run_window() {
    local n=$1 field=$2 base="$out/$1-$2"
    mkdir -p "$base"/{home/items,config,run,data,state,cache}
    python3 -B scripts/view_profile.py "$base/config"
    printf '{"version":1,"global":{"sortField":%d,"sortDescending":false,"mode":"details"}}' "$field" >"$base/config/hics-fm/views.json"
    python3 - "$base/home/items" "$n" <<'PY'
from pathlib import Path
import os, sys
root = Path(sys.argv[1])
for i in reversed(range(int(sys.argv[2]))):
    path = root / f"{i:06}.txt"
    path.write_bytes(b"x" * (i % 11))
    stamp = 1700000000 + int(sys.argv[2]) - i
    os.utime(path, (stamp, stamp))
PY
    (cd "$base/home"
     timeout 150 env -i HOME="$PWD" XDG_CONFIG_HOME="$base/config" XDG_RUNTIME_DIR="$base/run" \
      XDG_DATA_HOME="$base/data" XDG_STATE_HOME="$base/state" XDG_CACHE_HOME="$base/cache" \
      TMPDIR="$base/run" PATH=/usr/bin LANG=ru_RU.UTF-8 QT_QPA_PLATFORM=offscreen QT_QUICK_BACKEND=software \
      COUNT="$n" FIELD="$field" LD_PRELOAD="$out/probe.so" FRAME="$base/frame.png" "$app") | tee "$base/log"
    grep -q "^PASS metadata window rows=$n " "$base/log"
    test -s "$base/frame.png"
}
run_window 5001 0
run_window 5000 0
run_window 5001 1
run_window 10000 0
run_window 10000 2
if [[ ${3:-} == stress ]]; then run_window 100000 0; fi
