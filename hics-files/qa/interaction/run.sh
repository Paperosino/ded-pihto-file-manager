#!/usr/bin/env bash
set -euo pipefail
# The parent retains qa.lock. Isolated activation accepts only standard descriptors.
binary=$(realpath "$1")
base=$(realpath -m "$2")
map=$(realpath qa/interaction/actions.json)
umask 077
mkdir "$base"
python3 -B scripts/check-interaction-map.py --self-test
g++ -shared -fPIC -o "$base/probe.so" qa/interaction/probe.cpp $(pkg-config --cflags --libs Qt6Quick Qt6Test)
for channel in mouse keyboard registry; do
    profile="$base/$channel"
    mkdir -p "$profile"/{home,run,config,cache,data,state}
    mkdir "$profile/config/hics-fm"
    printf "version = 1\n[a11y]\ncompact_rows = true\n" >"$profile/config/hics-fm/config.toml"
    (
        cd "$profile/home"
        for name in a b c d e; do cp /usr/bin/true "$name.txt"; chmod 700 "$name.txt"; done
        timeout 20 env -i HOME="$PWD" CHANNEL="$channel" ACTION_MAP="$map" XDG_CONFIG_HOME="$profile/config" \
            XDG_STATE_HOME="$profile/state" XDG_DATA_HOME="$profile/data" XDG_CACHE_HOME="$profile/cache" \
            XDG_RUNTIME_DIR="$profile/run" TMPDIR="$profile/run" PATH=/usr/bin LANG=ru_RU.UTF-8 \
            CUDA_CACHE_PATH="$profile/cache" QT_QPA_PLATFORM=offscreen QT_QUICK_BACKEND=software \
            LD_PRELOAD="$base/probe.so" "$binary" 9>&-
    )
done

run_exec() {
    mode=$1
    check=$2
    label=$3
    profile="$base/exec-$label"
    mkdir -p "$profile"/{home,run,config,cache,data,state}
    mkdir "$profile/config/hics-fm"
    printf "version = 1\n[a11y]\ncompact_rows = true\n[view]\nexec_double_click = \"%s\"\n" "$mode" > "$profile/config/hics-fm/config.toml"
    (
        cd "$profile/home"
        for name in a b c d e; do
            if [ "$check" = launch ]; then
                printf '#!/bin/sh\nprintf yes > "$HOME/../launched"\n' > "$name.txt"
                chmod 700 "$name.txt"
            elif [ "$check" = foreign ]; then
                ln -sf /usr/bin/true "$name.txt"
            else
                cp /usr/bin/true "$name.txt"
                chmod 700 "$name.txt"
            fi
        done
        timeout 20 env -i HOME="$PWD" CHANNEL=mouse EXEC_CHECK="$check" ACTION_MAP="$map" \
            XDG_CONFIG_HOME="$profile/config" XDG_STATE_HOME="$profile/state" \
            XDG_DATA_HOME="$profile/data" XDG_CACHE_HOME="$profile/cache" \
            XDG_RUNTIME_DIR="$profile/run" TMPDIR="$profile/run" PATH=/usr/bin LANG=ru_RU.UTF-8 \
            CUDA_CACHE_PATH="$profile/cache" QT_QPA_PLATFORM=offscreen QT_QUICK_BACKEND=software \
            LD_PRELOAD="$base/probe.so" "$binary" 9>&-
    )
}
run_exec launch launch launch
run_exec open open open
run_exec launch foreign foreign
