#!/usr/bin/env bash
set -euo pipefail
binary=$(realpath "$1")
base=$(realpath -m "$2")
test=$(realpath qa/file-transfer/paste.py)
umask 077
mkdir "$base"
mkdir "$base"/{home,run,config,data,cache,state,source}
g++ -std=c++23 -shared -fPIC qa/file-transfer/paste.cpp -o "$base/paste.so" $(pkg-config --cflags --libs Qt6Quick Qt6Test)
g++ -std=c++23 -fPIC scripts/native-clipboard-peer.cpp -o "$base/peer" $(pkg-config --cflags --libs Qt6Gui wayland-client)
cd "$base"
timeout -k 5 140 env -i HOME="$base/home" XDG_RUNTIME_DIR="$base/run" XDG_STATE_HOME="$base/state" XDG_CONFIG_HOME="$base/config" \
 XDG_DATA_HOME="$base/data" XDG_CACHE_HOME="$base/cache" LANG=ru_RU.UTF-8 PATH=/usr/bin TMPDIR="$base/run" \
 QT_QPA_PLATFORM=wayland QT_QUICK_BACKEND=software DBUS_SYSTEM_BUS_ADDRESS=unix:path="$base/no-system" \
 dbus-run-session -- bash -ec '
 /usr/lib/xdg-document-portal &
 pid=$!
 trap "kill $pid || true; wait $pid || true" EXIT
 gdbus wait --session -t 8 org.freedesktop.portal.Documents
 python3 -B "$1" "$2"
 ' test "$test" "$binary"
