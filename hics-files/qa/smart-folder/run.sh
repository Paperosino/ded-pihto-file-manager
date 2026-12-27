#!/usr/bin/env bash
set -euo pipefail
binary=$(realpath "$1")
d=$(realpath -m "$2")
umask 077
mkdir "$d"
mkdir -p "$d"/{home,run,config,data,cache,scope/nested}
python3 -B scripts/view_profile.py "$d/config"
TMPDIR="$d/run" g++ -shared -fPIC -o "$d/probe.so" qa/smart-folder/probe.cpp $(pkg-config --cflags --libs Qt6Quick Qt6Test)
printf 'top-level\n' > "$d/scope/needle A.txt"
printf 'nested match\n' > "$d/scope/nested/needle Z#1.txt"
printf 'irrelevant\n' > "$d/scope/other.txt"
printf 'wrong scope\n' > "$d/home/needle B.txt"
env -i HOME="$d/home" XDG_CONFIG_HOME="$d/config" XDG_CACHE_HOME="$d/cache" \
    XDG_DATA_HOME="$d/data" XDG_RUNTIME_DIR="$d/run" TMPDIR="$d/run" PATH=/usr/bin LANG=ru_RU.UTF-8 \
    "${binary%/*}/hics-fm-cli" --saved add --places fixture "Smart results" needle "$d/scope" >"$d/added.json"
cd "$d/home"
timeout 45 env -i HOME="$PWD" XDG_CONFIG_HOME="$d/config" XDG_CACHE_HOME="$d/cache" \
    XDG_DATA_HOME="$d/data" XDG_RUNTIME_DIR="$d/run" TMPDIR="$d/run" PATH=/usr/bin LANG=ru_RU.UTF-8 \
    QT_QPA_PLATFORM=offscreen QT_QUICK_BACKEND=software LD_PRELOAD="$d/probe.so" D="$d" "$binary"
test -s "$d/sorted.png"
test -s "$d/properties.png"
test ! -e "$d/home/needle A.txt"
echo 'PASS smart folder sidebar scope sort and copy'
