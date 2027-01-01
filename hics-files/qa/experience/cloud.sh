#!/usr/bin/env bash
# E06. Private GVfs metadata service and disposable cloud mount layout.
set -euo pipefail
umask 077
app=$(realpath "$1")
base=$(realpath -m "$2")
mkdir "$base"
mkdir "$base"/{home,run,cache,config,data,state,storage}
chmod 1777 "$base/storage"
export TMPDIR="$base/run"
python3 -B scripts/view_profile.py "$base/config"
g++ -std=c++20 -shared -fPIC -o "$base/probe.so" qa/experience/cloud.cpp $(pkg-config --cflags --libs Qt6Quick Qt6Test)
dir="$base/run/gvfs/onedrive:host=test"
mkdir -p "$dir"
for i in {001..105};do printf content >"$dir/$i.png";done
for i in {001..105};do touch -d "@$((1700000000+10#$i))" "$dir/$i.png";done
cat >"$base/start" <<'SCRIPT'
set -eu
cd "$HOME"
gio set -t stringv 001.png metadata::emblems cloud-only
gio set -t stringv 002.png metadata::emblems available-offline
gio set -t stringv 003.png metadata::emblems sync-conflict
gio set -t stringv 004.png metadata::emblems sync-error
gio info -a metadata::emblems,access::can-read 001.png |tail -3
exec env LD_PRELOAD=/work/probe.so /app
SCRIPT
timeout 65 bwrap --die-with-parent --unshare-all --new-session --ro-bind /usr /usr \
 --symlink usr/lib /lib --symlink usr/lib /lib64 --ro-bind /etc /etc --proc /proc --dev /dev \
 --ro-bind "$app" /app --ro-bind "$(dirname "$app")/hics-fm-preview" /hics-fm-preview --bind "$base" /work \
 --bind "$base/storage" /var/tmp --bind "$base/storage" /tmp --chdir /work \
 /usr/bin/env -i HOME=/work/run/gvfs/onedrive:host=test XDG_STATE_HOME=/work/state \
 XDG_CACHE_HOME=/work/cache XDG_CONFIG_HOME=/work/config XDG_DATA_HOME=/work/data XDG_RUNTIME_DIR=/work/run TMPDIR=/work/run \
 QT_FORCE_STDERR_LOGGING=1 PATH=/usr/bin LANG=ru_RU.UTF-8 QT_QPA_PLATFORM=offscreen QT_QUICK_BACKEND=software dbus-run-session -- bash /work/start \
 >"$base/preview.log" 2>&1 || { tail -14 "$base/preview.log" >&2; exit 1; }
if grep -E 'hics-fm-qml:|Ambiguous shortcut' "$base/preview.log" >&2;then exit 1;fi
grep '^PASS E06' "$base/preview.log"
