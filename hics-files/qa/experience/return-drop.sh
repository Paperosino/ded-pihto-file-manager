#!/usr/bin/env bash
# F11 — packaged application, internal selection with native Qt drag events.
set -euo pipefail
umask 077
app=$(realpath "$1")
base=$(realpath -m "$2")
mkdir "$base"
mkdir "$base"/{home,run,cache,config,data,state,storage}
chmod 1777 "$base/storage"
export TMPDIR="$base/run"
python3 -B scripts/view_profile.py "$base/config"
probe=qa/experience/return-drop.cpp
options=()
mkdir "$base/home/folder" "$base/other" "$base/other/nested"
printf 'foreign' > "$base/other/file"
touch "$base/other"/z{1..7}
mkdir "$base/alias"
printf 'keep' > "$base/home/file"
before=$(stat -c '%d:%i:%s:%y:%z' "$base/home/"{folder,file})
g++ -shared -fPIC -o "$base/probe.so" "$probe" $(pkg-config --cflags --libs Qt6Quick Qt6Test)
timeout 90 bwrap --die-with-parent --unshare-all --new-session --ro-bind /usr /usr --ro-bind-try /var/cache/fontconfig /var/cache/fontconfig \
    --symlink usr/lib /lib --symlink usr/lib /lib64 --ro-bind /etc /etc --proc /proc --dev /dev \
    --ro-bind "$app" /app --ro-bind "$(dirname "$app")/hics-fm-preview" /hics-fm-preview \
    --ro-bind "$base/probe.so" /probe.so --bind "$base" /work --bind "$base/home" /work/alias \
    --bind "$base/storage" /var/tmp --bind "$base/storage" /tmp --chdir /work/home \
    /usr/bin/env -i HOME=/work/home XDG_STATE_HOME=/work/state \
    XDG_CACHE_HOME=/work/cache XDG_CONFIG_HOME=/work/config XDG_DATA_HOME=/work/data XDG_RUNTIME_DIR=/work/run TMPDIR=/work/run \
    PATH=/usr/bin LANG=en_US.UTF-8 QT_QPA_PLATFORM=offscreen QT_QUICK_BACKEND=software LD_PRELOAD=/probe.so "${options[@]}" /app \
    >"$base/preview.log" 2>&1 || { tail -30 "$base/preview.log" >&2; exit 1; }
if grep -E 'hics-fm-qml:|Ambiguous shortcut' "$base/preview.log" >&2; then
    exit 1
fi
grep '^PASS internal return' "$base/preview.log"
test "$before" = "$(stat -c '%d:%i:%s:%y:%z' "$base/home/"{folder,file})"
test "$(cat "$base/home/file")" = keep
test "$(find "$base/home" -mindepth 1 | wc -l)" = 2
grep '^PASS peer namesake' "$base/preview.log"
test "$(cat "$base/other/file")" = foreign
test ! -s "$base/state/hics-fm/undo.jsonl"
