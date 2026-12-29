#!/usr/bin/env bash
# REQ-KBD-001/131, §8.2.6. A single isolated profile across three processes.
set -euo pipefail
umask 077
app=$(realpath "$1")
base=$(realpath -m "$2")
mkdir "$base"
mkdir "$base"/{home,run,cache,config,data,state,storage}
chmod 1777 "$base/storage"
export TMPDIR="$base/run"
python3 -B scripts/view_profile.py "$base/config"
printf '\n[kbd]\nscheme = "default"\n' >>"$base/config/hics-fm/config.toml"
printf 'visible\n' >"$base/home/a.txt"
printf 'hidden\n' >"$base/home/.secret"
g++ -shared -fPIC -o "$base/probe.so" qa/keyboard/remap-extended.cpp \
    $(pkg-config --cflags --libs Qt6Quick Qt6Test)
for phase in transfer reset restart; do
    log="$base/$phase.log"
    timeout 90 bwrap --die-with-parent --unshare-all --new-session --cap-drop ALL \
        --ro-bind /usr /usr --ro-bind-try /var/cache/fontconfig /var/cache/fontconfig \
        --symlink usr/lib /lib --symlink usr/lib /lib64 --ro-bind /etc /etc --proc /proc --dev /dev \
        --ro-bind "$app" /app --ro-bind "$base/probe.so" /probe.so --bind "$base" /work \
        --bind "$base/storage" /var/tmp --bind "$base/storage" /tmp --chdir /work/home \
        /usr/bin/env -i HOME=/work/home CASE="$phase" XDG_STATE_HOME=/work/state \
        XDG_CACHE_HOME=/work/cache XDG_CONFIG_HOME=/work/config XDG_DATA_HOME=/work/data \
        XDG_RUNTIME_DIR=/work/run TMPDIR=/work/run PATH=/usr/bin LANG=en_US.UTF-8 \
        QT_QPA_PLATFORM=offscreen QT_QUICK_BACKEND=software LD_PRELOAD=/probe.so /app \
        >"$log" 2>&1 || { tail -30 "$log" >&2; exit 1; }
    if grep -E 'hics-fm-qml:|Ambiguous shortcut' "$log" >&2 ||
       [[ $(grep -Fxc "remap verified $phase" "$log") != 1 ]]; then
        tail -30 "$log" >&2
        exit 1
    fi
    python3 -B qa/keyboard/remap-extended.py "$base" "$phase"
done
echo 'PASS keyboard conflict transfer, retained alias, reset and restart'
