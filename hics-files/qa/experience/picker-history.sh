#!/usr/bin/env bash
# H23. APP OUT
set -euo pipefail
umask 077
app=$(realpath "$1")
base=$(realpath -m "$2")
mkdir "$base"
mkdir "$base"/{home,run,cache,config,data,state,storage}
chmod 1777 "$base/storage"
export TMPDIR="$base/run"
python3 -B scripts/view_profile.py "$base/config"
mkdir -p "$base/config/hics-fm"
cat > "$base/config/hics-fm/bookmarks.toml" <<'MARKS'
version=1
[[bookmark]]
id="fixture"
uri="file:///work/D"
label="Picker fixture"
order=10
MARKS
for n in {10..39}; do
    mkdir "$base/target$n"
    printf '\n[[bookmark]]\nid="mark%s"\nuri="file:///work/target%s"\nlabel="Project %s"\nsection="Projects"\norder=%s\n' \
        "$n" "$n" "$n" "$((n+10))" >>"$base/config/hics-fm/bookmarks.toml"
done
mkdir "$base"/home/sub{01..80} "$base"/{B,D} "$base/B/C"
g++ -shared -fPIC -o "$base/probe.so" qa/experience/picker-history.cpp $(pkg-config --cflags --libs Qt6Quick Qt6Test)
timeout 90 bwrap --die-with-parent --unshare-all --new-session --ro-bind /usr /usr --ro-bind-try /var/cache/fontconfig /var/cache/fontconfig \
    --symlink usr/lib /lib --symlink usr/lib /lib64 --ro-bind /etc /etc --proc /proc --dev /dev \
    --ro-bind "$app" /app --ro-bind "$base/probe.so" /probe.so --bind "$base" /work \
    --bind "$base/storage" /var/tmp --bind "$base/storage" /tmp --chdir /work/home \
    /usr/bin/env -i HOME=/work/home XDG_STATE_HOME=/work/state \
    XDG_CACHE_HOME=/work/cache XDG_CONFIG_HOME=/work/config XDG_DATA_HOME=/work/data XDG_RUNTIME_DIR=/work/run TMPDIR=/work/run \
    PATH=/usr/bin LANG=en_US.UTF-8 QT_QPA_PLATFORM=offscreen QT_QUICK_BACKEND=software LD_PRELOAD=/probe.so /app \
    >"$base/picker.log" 2>&1 || { echo "picker exited $?" >&2; tail -30 "$base/picker.log" >&2; exit 1; }
if grep -E 'hics-fm-qml:|Ambiguous shortcut' "$base/picker.log" >&2; then
    exit 1
fi
grep -Fx "PASS picker history scroll branch cancel reopen" "$base/picker.log"
