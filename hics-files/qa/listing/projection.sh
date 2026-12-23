#!/usr/bin/env bash
set -euo pipefail
umask 077
app=$(realpath "$1")
out=$(realpath -m "$2")
mkdir "$out"
mkdir "$out"/{home,run,config,data,state,cache} "$out/home/subdir"
python3 -B - "$out/home" <<'FIXTURES'
from pathlib import Path
from PIL import Image
import sys
home = Path(sys.argv[1])
for i in range(64):
    if i % 2:
        (home / f"{i:03}.txt").write_text("text")
    else:
        Image.new("RGB", (4, 4), "red").save(home / f"{i:03}.png")
FIXTURES
g++ -std=c++20 -shared -fPIC -o "$out/probe.so" qa/listing/projection.cpp $(pkg-config --cflags --libs Qt6Quick)
timeout 45 env -i HOME="$out/home" TMPDIR="$out/run" XDG_RUNTIME_DIR="$out/run" \
 XDG_CONFIG_HOME="$out/config" XDG_CACHE_HOME="$out/cache" XDG_STATE_HOME="$out/state" \
 XDG_DATA_HOME="$out/data" PATH=/usr/bin LANG=ru_RU.UTF-8 QT_QPA_PLATFORM=offscreen \
 QT_QUICK_BACKEND=software LD_PRELOAD="$out/probe.so" "$app"
test ! -e "$out/home/added.txt"
test "$(stat -c %h "$out/home/001.txt")" -eq 1
