#!/usr/bin/env bash
# REQ-KBD-092 §15. Each case starts with empty undo history.
set -euo pipefail
umask 077
app=$(realpath "$1")
root=$(realpath -m "$2")
mkdir "$root"
export TMPDIR="$root"
g++ -shared -fPIC -o "$root/probe.so" qa/keyboard/rename.cpp $(pkg-config --cflags --libs Qt6Quick Qt6Test)
status=0
for mode in 9 10 11; do
    base="$root/$mode"
    mkdir "$base"
    mkdir "$base"/{home,run,cache,config,data,state,storage}
    chmod 1777 "$base/storage"
    export TMPDIR="$base/run"
    python3 -B scripts/view_profile.py "$base/config"
    printf 'visible\n' >"$base/home/a.txt"
    printf 'hidden\n' >"$base/home/b.txt"
    timeout 90 bwrap --die-with-parent --unshare-all --new-session --ro-bind /usr /usr --ro-bind-try /var/cache/fontconfig /var/cache/fontconfig \
        --symlink usr/lib /lib --symlink usr/lib /lib64 --ro-bind /etc /etc --proc /proc --dev /dev \
        --ro-bind "$app" /app --ro-bind "$root/probe.so" /probe.so --bind "$base" /work \
        --bind "$base/storage" /var/tmp --bind "$base/storage" /tmp --chdir /work/home \
        /usr/bin/env -i HOME=/work/home CASE="$mode" XDG_STATE_HOME=/work/state \
        XDG_CACHE_HOME=/work/cache XDG_CONFIG_HOME=/work/config XDG_DATA_HOME=/work/data XDG_RUNTIME_DIR=/work/run TMPDIR=/work/run \
        PATH=/usr/bin LANG=en_US.UTF-8 QT_QPA_PLATFORM=offscreen QT_QUICK_BACKEND=software LD_PRELOAD=/probe.so /app \
        >"$base/$mode.log" 2>&1 || { tail -20 "$base/$mode.log" >&2; status=1; continue; }
    if grep -E 'hics-fm-qml:|Ambiguous shortcut' "$base/$mode.log" >&2; then
        status=1; continue
    fi
    grep "^PASS $mode " "$base/$mode.log" || status=1
done
exit "$status"
