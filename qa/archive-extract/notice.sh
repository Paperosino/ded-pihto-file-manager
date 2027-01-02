#!/usr/bin/env bash
set -euo pipefail
binary=$(realpath "$1")
base=$(realpath -m "$2")
qa=$(realpath qa/archive-extract)
umask 077
mkdir "$base"
g++ -shared -fPIC -o "$base/probe.so" "$qa/probe.cpp" $(pkg-config --cflags --libs Qt6Quick Qt6Test)
for mode in open escaped temporary expired blocked damaged discard manual stop invalid; do
    d="$base/$mode"
    mkdir -p "$d"/{home,run,config,data,state,cache}
    if [[ $mode == temporary ]]; then
        mkdir "$d/storage"
        chmod 1777 "$d/storage"
        timeout -k 3 55 bwrap --die-with-parent --unshare-all --new-session --ro-bind /usr /usr \
            --symlink usr/lib /lib --symlink usr/lib /lib64 --ro-bind /etc /etc --proc /proc --dev /dev \
            --ro-bind "$binary" /app --ro-bind "$qa" /qa --ro-bind "$base/probe.so" /probe.so \
            --bind "$d" /work --bind "$d/storage" /var/tmp --bind "$d/run" /tmp --chdir /work/home \
            /usr/bin/env -i HOME=/work/home CASE=notice-temporary D=/work XDG_STATE_HOME=/work/state \
            XDG_CONFIG_HOME=/work/config XDG_DATA_HOME=/work/data XDG_RUNTIME_DIR=/work/run TMPDIR=/work/run \
            PATH=/usr/bin LANG=ru_RU.UTF-8 QT_QPA_PLATFORM=offscreen QT_QUICK_BACKEND=software \
            dbus-run-session -- python3 -B /qa/notice.py /probe.so /app
        continue
    fi
    (
        cd "$d/home"
        timeout -k 3 55 env -i HOME="$PWD" CASE="notice-$mode" D="$d" XDG_STATE_HOME="$d/state" \
            XDG_CONFIG_HOME="$d/config" XDG_DATA_HOME="$d/data" XDG_RUNTIME_DIR="$d/run" XDG_CACHE_HOME="$d/cache" \
            TMPDIR="$d/run" PATH=/usr/bin LANG=ru_RU.UTF-8 QT_QPA_PLATFORM=offscreen QT_QUICK_BACKEND=software \
            dbus-run-session -- python3 -B "$qa/notice.py" "$base/probe.so" "$binary"
    )
done
