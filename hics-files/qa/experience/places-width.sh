#!/usr/bin/env bash
# F10 — resize the Places sidebar, keep the preference across narrow mode/restart.
set -euo pipefail
umask 077
app=$(realpath "$1")
base=$(realpath -m "$2")
locale=${3:-en_US.UTF-8}
mkdir "$base"
mkdir "$base"/{home,run,cache,config,data,state,storage}
chmod 1777 "$base/storage"
export TMPDIR="$base/run"
python3 -B scripts/view_profile.py "$base/config"
for i in $(seq 1 100); do
    mkdir "$base/home/folder$i"
    printf '[[bookmark]]\nid="test%s"\nuri="file:///work/home/folder%s"\nlabel="Folder %s"\nicon="folder"\norder=%s\n' "$i" "$i" "$i" "$i"
done >"$base/bookmarks"
{ echo "version = 1"; cat "$base/bookmarks"; } > "$base/config/hics-fm/bookmarks.toml"
g++ -shared -fPIC -o "$base/probe.so" qa/experience/places-width.cpp \
    $(pkg-config --cflags --libs Qt6Quick Qt6Test)
run_phase() {
    local phase=$1
    local expected=${2:-0}
    timeout 120 bwrap --die-with-parent --unshare-all --new-session \
        --ro-bind /usr /usr --ro-bind-try /var/cache/fontconfig /var/cache/fontconfig \
        --symlink usr/lib /lib --symlink usr/lib /lib64 --ro-bind /etc /etc --proc /proc --dev /dev \
        --ro-bind "$app" /app \
        --ro-bind "$(dirname "$app")/hics-fm-preview" /hics-fm-preview \
        --ro-bind "$base/probe.so" /probe.so --bind "$base" /work --chdir /work/home \
        /usr/bin/env -i HOME=/work/home XDG_STATE_HOME=/work/state \
        XDG_CACHE_HOME=/work/cache XDG_CONFIG_HOME=/work/config XDG_DATA_HOME=/work/data \
        XDG_RUNTIME_DIR=/work/run TMPDIR=/work/run TEST_PHASE="$phase" \
        TEST_LOCALE="$locale" TEST_EXPECT_WIDTH="$expected" PATH=/usr/bin LANG="$locale" \
        QT_QPA_PLATFORM=offscreen QT_QUICK_BACKEND=software LD_PRELOAD=/probe.so /app \
        >"$base/$phase.log" 2>&1 || { tail -40 "$base/$phase.log" >&2; exit 1; }
    if grep -E 'hics-fm-qml:|Ambiguous shortcut' "$base/$phase.log" >&2; then
        exit 1
    fi
    grep '^PASS places-width' "$base/$phase.log"
}
run_phase resize 0
run_phase restart 480
