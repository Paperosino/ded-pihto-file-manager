#!/usr/bin/env bash
# REQ-KBD-131 / META-141. Each stage starts a new process on the same profile.
set -euo pipefail
umask 077
app=$(realpath "$1")
base=$(realpath -m "$2")
mkdir "$base"
export TMPDIR="$base"
fixture="$base/profile"
mkdir -p "$fixture"/{home,run,cache,config,data,state,storage}
chmod 1777 "$fixture/storage"
python3 -B scripts/view_profile.py "$fixture/config"
inode=$(python3 -B qa/keyboard/tag-color.py prepare "$fixture")
g++ -shared -fPIC -o "$base/probe.so" qa/keyboard/tag-color.cpp \
    $(pkg-config --cflags --libs Qt6Quick Qt6Test)
for stage in cancel keyboard pointer clear; do
    log="$base/$stage.log"
    timeout 90 bwrap --die-with-parent --unshare-all --new-session --cap-drop ALL \
        --ro-bind /usr /usr --ro-bind-try /var/cache/fontconfig /var/cache/fontconfig \
        --symlink usr/lib /lib --symlink usr/lib /lib64 --ro-bind /etc /etc --proc /proc --dev /dev \
        --ro-bind "$app" /app --ro-bind "$base/probe.so" /probe.so --bind "$fixture" /work \
        --bind "$fixture/storage" /var/tmp --bind "$fixture/storage" /tmp --chdir /work/home \
        /usr/bin/env -i HOME=/work/home STAGE="$stage" XDG_STATE_HOME=/work/state \
        XDG_CACHE_HOME=/work/cache XDG_CONFIG_HOME=/work/config XDG_DATA_HOME=/work/data \
        XDG_RUNTIME_DIR=/work/run TMPDIR=/work/run PATH=/usr/bin LANG=en_US.UTF-8 \
        QT_QPA_PLATFORM=offscreen QT_QUICK_BACKEND=software LD_PRELOAD=/probe.so /app \
        >"$log" 2>&1 || { code=$?; tail -30 "$log" >&2; exit "$code"; }
    marker="PASS tag color $stage"
    if grep -E 'hics-fm-qml:|Ambiguous shortcut|Binding loop' "$log" >&2 || [[ $(grep -Fxc "$marker" "$log") != 1 ]]; then
        tail -30 "$log" >&2
        exit 1
    fi
    python3 -B qa/keyboard/tag-color.py "$stage" "$fixture" "$inode"
    printf '%s and disk evidence\n' "$marker"
done
