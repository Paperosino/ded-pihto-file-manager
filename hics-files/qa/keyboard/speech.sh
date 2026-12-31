#!/usr/bin/env bash
# REQ-A11Y-042. Qt announcement delivery for a two-file keyboard copy.
set -euo pipefail
umask 077
app=$(realpath "$1")
base=$(realpath -m "$2")
mkdir "$base"
export TMPDIR="$base"
qt=$(pkg-config --variable=includedir Qt6Gui)
version=$(pkg-config --modversion Qt6Gui)
g++ -shared -fPIC -o "$base/probe.so" qa/keyboard/speech.cpp \
    -I"$qt/QtGui/$version" -I"$qt/QtGui/$version/QtGui" \
    -I"$qt/QtCore/$version" -I"$qt/QtCore/$version/QtCore" \
    $(pkg-config --cflags --libs Qt6Quick Qt6Test)
probe="$base/probe.so"
for mode in direct conflict; do
expected=direct
extra=()
if [[ $mode == conflict ]]; then
    expected="conflict retry"
    extra=(HICS_SPEECH_CONFLICT=1)
    base="$base/conflict"
fi
fixture="$base/fixture"
mkdir -p "$fixture"/{home,run,cache,config,data,state,storage,dest}
chmod 1777 "$fixture/storage"
python3 -B scripts/view_profile.py "$fixture/config"
printf first >"$fixture/home/a"
printf second >"$fixture/home/b"
trash="$fixture/data/Trash"
mkdir -p "$trash"/{files,info}
for name in control-a.txt control-b.txt; do
    printf '%s' "$name" >"$trash/files/$name"
    printf '[Trash Info]\nPath=/work/home/%s\nDeletionDate=2026-01-01T10:00:00\n' "$name" >"$trash/info/$name.trashinfo"
done
timeout 60 bwrap --die-with-parent --unshare-all --new-session --ro-bind /usr /usr \
    --symlink usr/lib /lib --symlink usr/lib /lib64 --ro-bind /etc /etc --proc /proc --dev /dev \
    --ro-bind "$app" /app --ro-bind "$probe" /probe.so --bind "$fixture" /work \
    --bind "$fixture/storage" /var/tmp --bind "$fixture/storage" /tmp --chdir /work/home \
    /usr/bin/env -i "${extra[@]}" HOME=/work/home QT_ACCESSIBILITY=1 XDG_STATE_HOME=/work/state \
    XDG_CACHE_HOME=/work/cache XDG_CONFIG_HOME=/work/config XDG_DATA_HOME=/work/data XDG_RUNTIME_DIR=/work/run TMPDIR=/work/run \
    PATH=/usr/bin LANG=en_US.UTF-8 QT_QPA_PLATFORM=offscreen QT_QUICK_BACKEND=software LD_PRELOAD=/probe.so /app \
    >"$base/probe.log" 2>&1 || { tail -30 "$base/probe.log" >&2; exit 1; }
grep -Fx "PASS motion trash $expected" "$base/probe.log"
grep -qx 'PASS keyboard speech' "$base/probe.log"
if grep -E 'hics-fm-qml:|Ambiguous shortcut' "$base/probe.log" >&2; then exit 1; fi
for name in control-a.txt control-b.txt; do
    printf '%s' "$name" | cmp - "$trash/files/$name"
    grep -Fxq "Path=/work/home/$name" "$trash/info/$name.trashinfo"
done
done
echo 'PASS keyboard speech'
