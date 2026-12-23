#!/usr/bin/env bash
set -euo pipefail
binary=$(realpath "$1")
base=$(realpath -m "$2")
test=$(realpath qa/file-transfer/send.py)
umask 077
mkdir "$base"
mkdir "$base"/{home,run,config,data,cache,state,source}
g++ -std=c++17 -shared -fPIC qa/file-transfer/probe.cpp -o "$base/probe.so" $(pkg-config --cflags --libs Qt6Quick)
cd "$base"
timeout -k 5 65 env -i HOME="$base/home" XDG_RUNTIME_DIR="$base/run" XDG_STATE_HOME="$base/state" XDG_CONFIG_HOME="$base/config" \
 XDG_DATA_HOME="$base/data" XDG_CACHE_HOME="$base/cache" LANG=ru_RU.UTF-8 PATH=/usr/bin TMPDIR="$base/run" \
 QT_QPA_PLATFORM=offscreen QT_QUICK_BACKEND=software DBUS_SYSTEM_BUS_ADDRESS=unix:path="$base/no-system" \
 dbus-run-session -- bash -ec '
 /usr/lib/xdg-document-portal &
 pid=$!
 trap "kill $pid || true; wait $pid || true" EXIT
 gdbus wait --session -t 8 org.freedesktop.portal.Documents
 python3 -B "$1" "$2"
 ' test "$test" "$binary"
