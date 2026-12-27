#!/usr/bin/env bash
# REQ-KBD-092. Separate profiles prevent session restoration between scenarios.
set -euo pipefail
umask 077
app=$(realpath "$1")
base=$(realpath -m "$2")
mkdir "$base"
export TMPDIR="$base"
g++ -shared -fPIC -o "$base/probe.so" qa/keyboard/routes.cpp $(pkg-config --cflags --libs Qt6Quick Qt6Test)
failed=0
for mode in 7 20 17 18 19 8; do
    fixture="$base/$mode"
    mkdir -p "$fixture"/{home,run,cache,config,data,state,storage,dest,move,occupied}
    chmod 1777 "$fixture/storage"
    python3 -B scripts/view_profile.py "$fixture/config"
    printf 'source' >"$fixture/home/a"
    if (( mode >= 17 && mode <= 19 )); then
        printf 'second' >"$fixture/home/b"
        printf 'third' >"$fixture/home/отчёт"
    fi
    printf 'old' >"$fixture/occupied/a"
    timeout 60 bwrap --die-with-parent --unshare-all --new-session --ro-bind /usr /usr \
        --symlink usr/lib /lib --symlink usr/lib /lib64 --ro-bind /etc /etc --proc /proc --dev /dev \
        --ro-bind "$app" /app --ro-bind "$base/probe.so" /probe.so --bind "$fixture" /work \
        --bind "$fixture/storage" /var/tmp --bind "$fixture/storage" /tmp --chdir /work/home \
        /usr/bin/env -i HOME=/work/home CASE="$mode" XDG_STATE_HOME=/work/state \
        XDG_CACHE_HOME=/work/cache XDG_CONFIG_HOME=/work/config XDG_DATA_HOME=/work/data XDG_RUNTIME_DIR=/work/run TMPDIR=/work/run \
        PATH=/usr/bin LANG=en_US.UTF-8 QT_QPA_PLATFORM=offscreen QT_QUICK_BACKEND=software LD_PRELOAD=/probe.so /app \
        >"$base/$mode.log" 2>&1 || { tail -5 "$base/$mode.log" >&2; failed=1; continue; }
    grep -x "PASS keyboard $mode" "$base/$mode.log"
    if grep -E 'hics-fm-qml:|Ambiguous shortcut' "$base/$mode.log" >&2; then failed=1; fi
done
exit "$failed"
