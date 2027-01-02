#!/usr/bin/env bash
set -euo pipefail
binary=$(realpath "$1")
base=$(realpath -m "$2")
qa=$(realpath qa/archive-create)
umask 077
mkdir "$base"
g++ -shared -fPIC -o "$base/probe.so" "$qa/probe.cpp" $(pkg-config --cflags --libs Qt6Quick Qt6Test)
for mode in open escaped multiple directory expired blocked dismiss conflict part replace cancel nonempty; do
    d="$base/$mode"
    mkdir -p "$d"/{home,run,config,data,state,cache}
    (
        cd "$d/home"
        timeout -k 3 35 env -i HOME="$PWD" CASE="$mode" TAR_BUS=1 D="$d" XDG_STATE_HOME="$d/state" \
            XDG_CONFIG_HOME="$d/config" XDG_DATA_HOME="$d/data" XDG_RUNTIME_DIR="$d/run" XDG_CACHE_HOME="$d/cache" \
            TMPDIR="$d/run" PATH=/usr/bin LANG=ru_RU.UTF-8 QT_QPA_PLATFORM=offscreen QT_QUICK_BACKEND=software \
            dbus-run-session -- python3 -B "$qa/notice.py" "$base/probe.so" "$binary"
    )
done
