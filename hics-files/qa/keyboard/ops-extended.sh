#!/usr/bin/env bash
# REQ-KBD-131 §8.2.3. Each operation gets a new profile and an isolated clipboard.
set -euo pipefail
umask 077
case ${3:-} in
    '') modes=(dismiss cancel-name second partial) ;;
    partial) modes=(partial) ;;
    errors) modes=(errors) ;; # REQ-KBD-001 §13 №122
    *) echo "unknown keyboard ops case" >&2; exit 2 ;;
esac
app=$(realpath "$1")
base=$(realpath -m "$2")
mkdir "$base"
export TMPDIR="$base"
g++ -shared -fPIC -o "$base/probe.so" qa/keyboard/ops-extended.cpp \
    $(pkg-config --cflags --libs Qt6Quick Qt6Test)
for mode in "${modes[@]}"; do
    fixture="$base/$mode"
    mkdir -p "$fixture"/{home,dest,run,cache,config,data,state,storage}
    chmod 1777 "$fixture/storage"
    python3 -B scripts/view_profile.py "$fixture/config"
    python3 -B qa/keyboard/ops-extended.py prepare "$fixture"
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
    if grep -E 'hics-fm-qml:|Ambiguous shortcut' "$log" >&2 || ! grep -Fxq "PASS keyboard ops $mode" "$log"; then
        tail -30 "$log" >&2
        exit 1
    fi
    if [[ $mode == partial ]]; then
        test "$(grep -Fxc 'verified journal reopen copied=9 errors=1 uri=05.bin focus=list' "$log")" = 1
    fi
    python3 -B qa/keyboard/ops-extended.py verify "$fixture"
    echo "PASS keyboard ops $mode and disk evidence"
done
