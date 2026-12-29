#!/usr/bin/env bash
set -euo pipefail
binary=$(realpath "$1")
base=$(realpath -m "$2")
qa=$(realpath qa/portal)
umask 077
mkdir "$base"
cd "$base"
g++ -std=c++17 -shared -fPIC "$qa/trash.cpp" -o driver.so $(pkg-config --cflags --libs Qt6Quick Qt6Test)
for mode in real local deny unknown malformed lost unchanged replacement symlink directory readonly absent cancel cancel-moved cancel-batch timeout; do
    mkdir -p "$mode"/{service,run,config,cache,data,state,home}
    (
        cd "$mode"
        python3 -B "$qa/../../scripts/view_profile.py" "$PWD/config"
        timeout -k 3 28 env -i HOME="$PWD/service" XDG_RUNTIME_DIR="$PWD/run" XDG_DATA_HOME="$PWD/service/data" \
            XDG_STATE_HOME="$PWD/service/state" XDG_CACHE_HOME="$PWD/cache" XDG_CONFIG_HOME="$PWD/config" \
            PATH=/usr/bin LANG=ru_RU.UTF-8 TMPDIR="$PWD/run" dbus-run-session -- python3 -B "$qa/trash.py" "$binary" "$mode"
    )
done
