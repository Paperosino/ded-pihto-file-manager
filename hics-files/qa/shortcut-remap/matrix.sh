#!/usr/bin/env bash
# REQ-KBD-133. Configure a view-local action before startup.
set -euo pipefail
umask 077
app=$(realpath "$1")
base=$(realpath -m "$2")
mkdir "$base"
mkdir "$base"/{home,run,cache,config,data,state,storage}
chmod 1777 "$base/storage"
export TMPDIR="$base/run"
python3 -B scripts/view_profile.py "$base/config"
printf 'visible\n' >"$base/home/a.txt"
printf 'hidden\n' >"$base/home/.secret"
g++ -shared -fPIC -o "$base/probe.so" qa/shortcut-remap/matrix.cpp $(pkg-config --cflags --libs Qt6Quick Qt6Test)
printf 'second\n' >"$base/home/b.txt"
mkdir -p "$base/config/hics-fm"
printf '\n[kbd.bindings]\nall = ["Ctrl+Alt+J"]\n' >>"$base/config/hics-fm/config.toml"
for mode in matrix; do
    timeout 90 bwrap --die-with-parent --unshare-all --new-session --ro-bind /usr /usr \
        --symlink usr/lib /lib --symlink usr/lib /lib64 --ro-bind /etc /etc --proc /proc --dev /dev \
        --ro-bind "$app" /app --ro-bind "$base/probe.so" /probe.so --bind "$base" /work \
        --bind "$base/storage" /var/tmp --bind "$base/storage" /tmp --chdir /work/home \
        /usr/bin/env -i HOME=/work/home CASE="$mode" XDG_STATE_HOME=/work/state \
        XDG_CACHE_HOME=/work/cache XDG_CONFIG_HOME=/work/config XDG_DATA_HOME=/work/data XDG_RUNTIME_DIR=/work/run TMPDIR=/work/run \
        PATH=/usr/bin LANG=en_US.UTF-8 QT_QPA_PLATFORM=offscreen QT_QUICK_BACKEND=software LD_PRELOAD=/probe.so /app \
        >"$base/$mode.log" 2>&1 || { tail -20 "$base/$mode.log" >&2; exit 1; }
    if grep -E 'hics-fm-qml:|Ambiguous shortcut' "$base/$mode.log" >&2; then
        exit 1
    fi
    grep -qx "matrix complete" "$base/$mode.log"
done
echo 'PASS editable registry, profiles, conflicts and local selection'
