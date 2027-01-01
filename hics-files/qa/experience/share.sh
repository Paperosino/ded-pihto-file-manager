#!/usr/bin/env bash
# E04. Isolated recipients.
set -euo pipefail
umask 077
app=$(realpath "$1")
base=$(realpath -m "$2")
mkdir "$base"
mkdir "$base"/{home,run,cache,config,data,state,storage}
chmod 1777 "$base/storage"
export TMPDIR="$base/run"
python3 -B scripts/view_profile.py "$base/config"
printf proof >"$base/home/test.txt"
cp qa/experience/share.py "$base/"
g++ -std=c++20 -shared -fPIC -o "$base/probe.so" qa/experience/share.cpp $(pkg-config --cflags --libs Qt6Quick Qt6Test)
printf '%s\n' '#!/usr/bin/bash' 'printf "%s\\n" "$@" >/work/device' >"$base/cli"
chmod 700 "$base/cli"
extra=()
if [[ ${3:-} == offline ]]; then extra=(NO_DEVICE=1); fi
timeout 55 bwrap --die-with-parent --unshare-all --new-session --ro-bind /usr /usr --ro-bind "$base/cli" /usr/bin/kdeconnect-cli \
 --symlink usr/lib /lib --symlink usr/lib /lib64 --ro-bind /etc /etc --proc /proc --dev /dev \
 --ro-bind "$app" /app --bind "$base" /work --bind "$base/storage" /tmp --chdir /work \
 /usr/bin/env -i "${extra[@]}" HOME=/work/home XDG_STATE_HOME=/work/state XDG_CACHE_HOME=/work/cache XDG_CONFIG_HOME=/work/config \
 XDG_DATA_HOME=/work/data XDG_RUNTIME_DIR=/work/run TMPDIR=/work/run QT_FORCE_STDERR_LOGGING=1 \
 HICS_FM_UI_LANGUAGE=ru PATH=/usr/bin LANG=ru_RU.UTF-8 QT_QPA_PLATFORM=offscreen QT_QUICK_BACKEND=software \
 dbus-run-session -- python3 -B share.py >"$base/log" 2>&1 || { tail -20 "$base/log"; exit 1; }
grep 'PASS E04' "$base/log"
if grep 'hics-fm-qml:' "$base/log"; then exit 1; fi
