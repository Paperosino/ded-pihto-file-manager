#!/usr/bin/env bash
# F01 — private ObjectManager and packaged app.
set -euo pipefail
umask 077
app=$(realpath "$1")
base=$(realpath -m "$2")
mkdir "$base"
mkdir "$base"/{home,run,cache,config,data,state,storage}
chmod 1777 "$base/storage"
export TMPDIR="$base/run"
python3 -B scripts/view_profile.py "$base/config"
probe=qa/experience/volumes.cpp
sections=""
marker="PASS devices"
if [[ ${4:-} == sections ]]; then
    probe=qa/experience/sections.cpp
    marker="PASS sections"
    sections=1
    for i in {1..48}; do
        mkdir "$base/home/folder$i"
        printf '[[bookmark]]\nid="test%s"\nuri="file:///work/home/folder%s"\nlabel="Folder %s"\nicon="folder"\norder=%s\n' "$i" "$i" "$i" "$i"
    done > "$base/bookmarks"
    # Recent without pins is one combined control. Exercise a real collapsible run.
    mkdir "$base/home/recent-pin"
    printf '[[bookmark]]\nid="recent-pin"\nuri="file:///work/home/recent-pin"\nlabel="Pinned"\nicon="folder"\norder=49\npin_slot="recent"\n' >> "$base/bookmarks"
    { echo "version = 1"; cat "$base/bookmarks"; } > "$base/config/hics-fm/bookmarks.toml"
fi
mkdir "$base"/{alpha,beta,external}
cp qa/experience/volumes.py "$base/"
g++ -shared -fPIC -o "$base/probe.so" "$probe" $(pkg-config --cflags --libs Qt6Quick Qt6Test Qt6DBus)
timeout 90 bwrap --die-with-parent --unshare-all --new-session --ro-bind /usr /usr --ro-bind-try /var/cache/fontconfig /var/cache/fontconfig \
    --symlink usr/lib /lib --symlink usr/lib /lib64 --ro-bind /etc /etc --proc /proc --dev /dev \
    --ro-bind "$app" /app --ro-bind "$(dirname "$app")/hics-fm-preview" /hics-fm-preview \
    --ro-bind "$base/probe.so" /probe.so --bind "$base" /work --bind "$base/home" /work/alias \
    --bind "$base/storage" /var/tmp --bind "$base/storage" /tmp --chdir /work/home \
    /usr/bin/env -i HOME=/work/home XDG_STATE_HOME=/work/state \
    XDG_CACHE_HOME=/work/cache XDG_CONFIG_HOME=/work/config XDG_DATA_HOME=/work/data XDG_RUNTIME_DIR=/work/run TMPDIR=/work/run \
    TEST_SECTIONS="$sections" PATH=/usr/bin LANG="${3:-en_US.UTF-8}" QT_QPA_PLATFORM=offscreen QT_QUICK_BACKEND=software dbus-run-session -- bash -c 'export DBUS_SYSTEM_BUS_ADDRESS="$DBUS_SESSION_BUS_ADDRESS"; exec python3 -B /work/volumes.py' \
    >"$base/preview.log" 2>&1 || { tail -30 "$base/preview.log" >&2; exit 1; }
if grep -E 'hics-fm-qml:|Ambiguous shortcut' "$base/preview.log" >&2; then
    exit 1
fi
grep "^$marker" "$base/preview.log"
