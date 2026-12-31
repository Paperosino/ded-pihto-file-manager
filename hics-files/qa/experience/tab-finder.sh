#!/usr/bin/env bash
set -euo pipefail
umask 077
app=$(realpath -e "$1")
d=$(realpath -m "$2")
mkdir "$d"
mkdir "$d"/{home,run,config,data,cache,local,right,nas,state,storage}
touch "$d/local/left.txt" "$d/right/right.txt" "$d/home/home.txt"
python3 -B scripts/view_profile.py "$d/config"
TMPDIR="$d/run" g++ -std=c++20 -shared -fPIC -o "$d/probe.so" qa/experience/tab-finder.cpp $(pkg-config --cflags --libs Qt6Quick Qt6Test)
mkdir -p "$d"/{local,remote}/common; touch "$d"/{local,remote}/common/item; cp -r "$d/config" "$d/other"
timeout 75 bwrap --die-with-parent --unshare-all --new-session --cap-drop ALL \
    --ro-bind /usr /usr --ro-bind-try /var/cache/fontconfig /var/cache/fontconfig \
    --symlink usr/lib /lib --symlink usr/lib /lib64 --ro-bind /etc /etc --proc /proc --dev /dev \
    --ro-bind "$app" /app --ro-bind "$d/probe.so" /probe.so --bind "$d" /work \
    --bind "$d/storage" /var/tmp --bind "$d/storage" /tmp --chdir /work/home \
    /usr/bin/env -i HOME=/work/home XDG_STATE_HOME=/work/state XDG_CACHE_HOME=/work/cache \
    XDG_CONFIG_HOME=/work/config XDG_DATA_HOME=/work/data XDG_RUNTIME_DIR=/work/run \
    TMPDIR=/work/run PATH=/usr/bin LANG=ru_RU.UTF-8 QT_QPA_PLATFORM=offscreen \
    HICS_FM_DISABLE_IO_URING=1 QT_QUICK_BACKEND=software dbus-run-session -- /usr/bin/bash -ec '
    TEST_FINDER_PEER=1 XDG_CONFIG_HOME=/work/other LD_PRELOAD=/probe.so /app --new-window /work/home &
    peer=$!
    LD_PRELOAD=/probe.so /app --new-window /work/home
    wait "$peer"
    ' 9>&- >"$d/test.log" 2>&1 || { tail -14 "$d/test.log"; exit 1; }
grep -F 'PASS finder homonyms remote secondary closed local' "$d/test.log"
if grep -E 'hics-fm-qml:|Binding loop|TypeError:|ReferenceError:' "$d/test.log"; then exit 1; fi
