#!/usr/bin/env bash
# E09. Snapper-compatible directory fixture. No snapshot creation or admin access.
set -euo pipefail
umask 077
app=$(realpath "$1")
base=$(realpath -m "$2")
mkdir "$base"
mkdir "$base"/{home,run,cache,config,data,state,storage}
chmod 1777 "$base/storage"
export TMPDIR="$base/run"
python3 -B scripts/view_profile.py "$base/config"
g++ -std=c++20 -shared -fPIC -o "$base/probe.so" qa/experience/versions.cpp $(pkg-config --cflags --libs Qt6Quick Qt6Test)
for id in 4 9 12 14; do
    mkdir -p "$base/.snapshots/$id/snapshot/home"
done
printf today > "$base/home/note #1.txt"
printf today > "$base/.snapshots/9/snapshot/home/note #1.txt"
printf older > "$base/.snapshots/12/snapshot/home/note #1.txt"
printf saved > "$base/.snapshots/4/snapshot/home/note #1.txt"
ln -s "/work/home/note #1.txt" "$base/.snapshots/14/snapshot/home/note #1.txt"
timeout 65 bwrap --die-with-parent --unshare-all --new-session --ro-bind /usr /usr \
 --symlink usr/lib /lib --symlink usr/lib /lib64 --ro-bind /etc /etc --proc /proc --dev /dev \
 --ro-bind "$app" /app --ro-bind "$(dirname "$app")/hics-fm-preview" /hics-fm-preview --bind "$base" /work \
 --bind "$base/storage" /var/tmp --bind "$base/storage" /tmp --chdir /work \
 /usr/bin/env -i HOME=/work/home XDG_STATE_HOME=/work/state \
 XDG_CACHE_HOME=/work/cache XDG_CONFIG_HOME=/work/config XDG_DATA_HOME=/work/data XDG_RUNTIME_DIR=/work/run TMPDIR=/work/run \
 QT_FORCE_STDERR_LOGGING=1 PATH=/usr/bin LANG=ru_RU.UTF-8 QT_QPA_PLATFORM=offscreen QT_QUICK_BACKEND=software dbus-run-session -- env LD_PRELOAD=/work/probe.so /app \
 >"$base/preview.log" 2>&1 || { tail -14 "$base/preview.log" >&2; exit 1; }
if grep -E 'hics-fm-qml:|Ambiguous shortcut' "$base/preview.log" >&2;then exit 1;fi
grep '^PASS E09' "$base/preview.log"
