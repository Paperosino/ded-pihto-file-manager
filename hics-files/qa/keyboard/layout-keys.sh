#!/usr/bin/env bash
# REQ-KBD-131 NAV-104/107. Keep the two layouts in separate fresh profiles.
set -euo pipefail
umask 077
app=$(realpath "$1")
base=$(realpath -m "$2")
mkdir "$base"
export TMPDIR="$base"
g++ -std=c++20 -Wall -Wextra -Werror -shared -fPIC -o "$base/probe.so" qa/keyboard/layout-keys.cpp \
    $(pkg-config --cflags --libs Qt6Quick Qt6Test)
for mode in orthodox spatial; do
    fixture="$base/$mode"
    mkdir -p "$fixture"/{home,proof,run,cache,config,data,state,storage}
    chmod 1777 "$fixture/storage"
    python3 -B scripts/view_profile.py "$fixture/config"
    python3 -B qa/keyboard/layout-keys.py prepare "$fixture"
    log="$base/$mode.log"
    timeout 90 bwrap --die-with-parent --unshare-all --new-session --cap-drop ALL \
        --ro-bind /usr /usr --ro-bind-try /var/cache/fontconfig /var/cache/fontconfig \
        --symlink usr/lib /lib --symlink usr/lib /lib64 --ro-bind /etc /etc --proc /proc --dev /dev \
        --ro-bind "$app" /app --ro-bind "$base/probe.so" /probe.so --bind "$fixture" /work \
        --bind "$fixture/storage" /var/tmp --bind "$fixture/storage" /tmp --chdir /work/home \
        /usr/bin/env -i HOME=/work/home CASE="$mode" XDG_STATE_HOME=/work/state \
        XDG_CACHE_HOME=/work/cache XDG_CONFIG_HOME=/work/config XDG_DATA_HOME=/work/data \
        XDG_RUNTIME_DIR=/work/run TMPDIR=/work/run PATH=/usr/bin LANG=en_US.UTF-8 \
        QT_QPA_PLATFORM=offscreen QT_QUICK_BACKEND=software LD_PRELOAD=/probe.so /app \
        >"$log" 2>&1 || { tail -30 "$log" >&2; exit 1; }
    if grep -E 'hics-fm-qml:|Ambiguous shortcut|^FAIL ' "$log" >&2 ||
       [[ $(grep "^layout verified " "$log") != "layout verified $mode" ]]; then
        tail -30 "$log" >&2
        exit 1
    fi
    python3 -B qa/keyboard/layout-keys.py verify "$fixture"
    echo "PASS keyboard layout $mode and independent evidence"
done
