#!/usr/bin/env bash
set -euo pipefail
binary=$(realpath "$1")
d=$(realpath -m "$2")
umask 077
mkdir "$d"
mkdir -p "$d"/{home,run,config,data,cache}
touch "$d/home/file"
g++ -shared -fPIC -o "$d/probe.so" qa/folder-state/resume.cpp $(pkg-config --cflags --libs Qt6Quick Qt6Test Qt6DBus)
python3 -B scripts/view_profile.py "$d/config"
cd "$d/home"
timeout 35 env -i HOME="$PWD" XDG_CONFIG_HOME="$d/config" XDG_CACHE_HOME="$d/cache" \
 XDG_DATA_HOME="$d/data" XDG_RUNTIME_DIR="$d/run" TMPDIR="$d/run" PATH=/usr/bin LANG=ru_RU.UTF-8 \
 QT_QPA_PLATFORM=offscreen QT_QUICK_BACKEND=software dbus-run-session -- bash -c '
 export DBUS_SYSTEM_BUS_ADDRESS="$DBUS_SESSION_BUS_ADDRESS"
 unset DBUS_SESSION_BUS_ADDRESS
 LD_PRELOAD="$1" exec "$2"' _ "$d/probe.so" "$binary"
