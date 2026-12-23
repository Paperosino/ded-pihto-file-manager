#!/usr/bin/env bash
set -euo pipefail
binary=$(realpath "$1")
base=$(realpath -m "$2")
umask 077
mkdir "$base"
g++ -shared -fPIC -o "$base/probe.so" qa/interaction/repeat.cpp $(pkg-config --cflags --libs Qt6Quick Qt6Test)
mkdir -p "$base"/{home,run,config,cache,data,state}
cd "$base/home"
touch {001..100}.txt
timeout 20 env -i HOME="$PWD" XDG_CONFIG_HOME="$base/config" \
    XDG_STATE_HOME="$base/state" XDG_DATA_HOME="$base/data" XDG_CACHE_HOME="$base/cache" \
    XDG_RUNTIME_DIR="$base/run" TMPDIR="$base/run" PATH=/usr/bin LANG=ru_RU.UTF-8 \
    CUDA_CACHE_PATH="$base/cache" QT_QPA_PLATFORM=offscreen QT_QUICK_BACKEND=software \
    LD_PRELOAD="$base/probe.so" "$binary"
