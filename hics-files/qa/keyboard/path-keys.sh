#!/usr/bin/env bash
# REQ-KBD-131/132. No external desktop session or user profile.
set -euo pipefail
umask 077
app=$(realpath -e "$1")
mkdir -- "$2"
out=$(realpath -e "$2")
work="$out/profile"
mkdir -p "$work"/{home,run,config,state,cache,data,storage}
chmod 1777 "$work/storage"
export TMPDIR="$work/run"
python3 -B scripts/view_profile.py "$work/config"
mkdir -p "$work/home/projects/"{"field notes","field notes old"}
printf 'origin\n' >"$work/home/origin.txt"
printf 'alpha\n' >"$work/home/projects/field notes/alpha.txt"
printf 'beta\n' >"$work/home/projects/field notes/two words.txt"
printf 'neighbor\n' >"$work/home/projects/field notes old/alpha.txt"
cp -a "$work/home" "$out/before"
g++ -std=c++20 -Wall -Wextra -Werror -shared -fPIC -o "$out/probe.so" qa/keyboard/path-keys.cpp \
    $(pkg-config --cflags --libs Qt6Quick Qt6Test)
timeout -k 3 60 bwrap --die-with-parent --unshare-all --new-session --cap-drop ALL \
    --ro-bind /usr /usr --ro-bind-try /var/cache/fontconfig /var/cache/fontconfig \
    --symlink usr/lib /lib --symlink usr/lib /lib64 --ro-bind /etc /etc --proc /proc --dev /dev \
    --ro-bind "$app" /app --ro-bind "$out/probe.so" /probe.so --bind "$work" /work \
    --bind "$work/storage" /var/tmp --bind "$work/storage" /tmp --chdir /work/home \
    /usr/bin/env -i HOME=/work/home XDG_STATE_HOME=/work/state XDG_CACHE_HOME=/work/cache \
    XDG_CONFIG_HOME=/work/config XDG_DATA_HOME=/work/data XDG_RUNTIME_DIR=/work/run \
    TMPDIR=/work/run PATH=/usr/bin LANG=en_US.UTF-8 QT_QPA_PLATFORM=offscreen \
    QT_QUICK_BACKEND=software LD_PRELOAD=/probe.so /app >"$out/probe.log" 2>&1 ||
    { tail -30 "$out/probe.log" >&2; exit 1; }
if grep -E 'hics-fm-qml:|Ambiguous shortcut|^FAIL ' "$out/probe.log" >&2 ||
   [[ $(grep -Fxc 'palette path verified' "$out/probe.log") != 1 ]]; then
    tail -30 "$out/probe.log" >&2
    exit 1
fi
for frame in cancel palette destination back; do test -s "$work/$frame.png"; done
diff -r --no-dereference "$out/before" "$work/home"
echo 'PASS keyboard palette path cancel navigate address rows and back'
