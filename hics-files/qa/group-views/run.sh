#!/usr/bin/env bash
# Each Qt test has a disposable profile and a private folder tree.
set -euo pipefail
binary=$(realpath "$1")
base=$(realpath -m "$2")
umask 077
mkdir "$base"
for fixture in header tree; do
    profile="$base/$fixture"
    mkdir -p "$profile"/{home,run,config}
    g++ -shared -fPIC -o "$profile/probe.so" "qa/group-views/$fixture.cpp" $(pkg-config --cflags --libs Qt6Quick Qt6Test)
    (
        cd "$profile/home"
        if [[ "$fixture" == header ]]; then
            touch item{01..40}.PNG file{01..50}.txt
        else
            mkdir child
            touch child/hidden.txt a.txt b.txt
        fi
        timeout 20 env -i HOME="$PWD" D="$profile" XDG_CONFIG_HOME="$profile/config" \
            XDG_RUNTIME_DIR="$profile/run" TMPDIR="$profile/run" PATH=/usr/bin LANG=ru_RU.UTF-8 \
            QT_QPA_PLATFORM=offscreen QT_QUICK_BACKEND=software LD_PRELOAD="$profile/probe.so" "$binary"
    )
done
