#!/usr/bin/env bash
# REQ-KBD-131, view projections reached with Ctrl+3/4/5.
set -euo pipefail
umask 077
app=$(realpath "$1")
base=$(realpath -m "$2")
mkdir "$base"
mkdir "$base"/{home,run,storage}
chmod 1777 "$base/storage"
export TMPDIR="$base/run"
mkdir -p "$base/home/a/b/c/d"
printf "nested\n" >"$base/home/a/b/c/d/nested.txt"
for image in first second; do
    printf "P3\n1 1\n255\n255 0 0\n" >"$base/home/$image.ppm"
done
g++ -shared -fPIC -o "$base/probe.so" qa/keyboard/projections.cpp $(pkg-config --cflags --libs Qt6Quick Qt6Test)
for mode in 3 4 5; do
    mkdir "$base/$mode" "$base/$mode"/{config,state,data,cache}
    python3 -B scripts/view_profile.py "$base/$mode/config"
    timeout 60 bwrap --die-with-parent --unshare-all --new-session --ro-bind /usr /usr --ro-bind-try /var/cache/fontconfig /var/cache/fontconfig \
        --symlink usr/lib /lib --symlink usr/lib /lib64 --ro-bind /etc /etc --proc /proc --dev /dev \
        --ro-bind "$app" /app --ro-bind "$base/probe.so" /probe.so --bind "$base" /work \
        --bind "$base/storage" /var/tmp --bind "$base/storage" /tmp --chdir /work/home \
        /usr/bin/env -i HOME=/work/home CASE="$mode" XDG_STATE_HOME=/work/"$mode"/state \
        XDG_CACHE_HOME=/work/"$mode"/cache XDG_CONFIG_HOME=/work/"$mode"/config XDG_DATA_HOME=/work/"$mode"/data XDG_RUNTIME_DIR=/work/run TMPDIR=/work/run \
        PATH=/usr/bin LANG=en_US.UTF-8 QT_QPA_PLATFORM=offscreen QT_QUICK_BACKEND=software LD_PRELOAD=/probe.so /app \
        >"$base/$mode.log" 2>&1 || { tail -20 "$base/$mode.log" >&2; exit 1; }
    if grep -E 'hics-fm-qml:|Ambiguous shortcut' "$base/$mode.log" >&2; then
        exit 1
    fi
    grep -E "^PASS $mode " "$base/$mode.log"
done
