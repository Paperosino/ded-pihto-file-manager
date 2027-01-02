#!/usr/bin/env bash
set -euo pipefail
binary=$(realpath "$1")
base=$(realpath -m "$2")
umask 077
mkdir "$base"
g++ -shared -fPIC -o "$base/probe.so" qa/drag-views/probe.cpp $(pkg-config --cflags --libs Qt6Quick Qt6Test)
for fixture in columns search; do
    profile="$base/$fixture"
    mkdir -p "$profile"/{home/child,run,config}
    python3 -B scripts/view_profile.py "$profile/config"
    (
        cd "$profile/home"
        touch child/{a,b,c}.txt 'needle #1.txt' z.txt
        timeout 20 env -i HOME="$PWD" D="$profile" CASE="$fixture" XDG_CONFIG_HOME="$profile/config" \
            XDG_RUNTIME_DIR="$profile/run" TMPDIR="$profile/run" PATH=/usr/bin LANG=ru_RU.UTF-8 \
            QT_QPA_PLATFORM=offscreen QT_QUICK_BACKEND=software LD_PRELOAD="$base/probe.so" "$binary"
    )
done
