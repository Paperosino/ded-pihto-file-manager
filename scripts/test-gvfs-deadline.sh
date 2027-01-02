#!/usr/bin/env bash
# Real Qt storage model, isolated session bus and deterministic GVfs D-Bus peer.
set -euo pipefail
umask 077
app=$(realpath "$1")
out=$(realpath -m "$2")
cd "$(dirname "$0")/.."
mkdir "$out"
[[ $(findmnt -no FSTYPE -T "$out") != tmpfs ]]
mkdir "$out"/{home,run,config,data,cache}
export TMPDIR="$out/run"
g++ -shared -fPIC scripts/gvfs_deadline.cpp -o "$out/probe.so" $(pkg-config --cflags --libs Qt6Quick)
env -i HOME="$out/home" XDG_RUNTIME_DIR="$out/run" XDG_CONFIG_HOME="$out/config" \
    XDG_CACHE_HOME="$out/cache" XDG_DATA_HOME="$out/data" TMPDIR="$out/run" \
    PATH=/usr/bin LANG=C.UTF-8 QT_QPA_PLATFORM=offscreen QT_QUICK_BACKEND=software \
    timeout -k 3 55 dbus-run-session -- python3 -B scripts/gvfs_deadline.py "$app" "$out"
