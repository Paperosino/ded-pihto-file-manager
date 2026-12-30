#!/usr/bin/env bash
# REQ-KBD-001 keyboard route 45, isolated two-file directory.
set -euo pipefail
umask 077
app=$(realpath "$1")
base=$(realpath -m "$2")
mkdir "$base"
mkdir "$base"/{home,run,cache,config,data,state,storage}
chmod 1777 "$base/storage"
export TMPDIR="$base/run"
python3 -B scripts/view_profile.py "$base/config" --name-order
printf "alpha\n" >"$base/home/a.txt"
printf "beta\n" >"$base/home/b.txt"
before=$(stat -c "%d:%i:%s:%y" "$base"/home/{a,b}.txt)
g++ -std=c++20 -Wall -Wextra -Werror -shared -fPIC -o "$base/probe.so" qa/keyboard/hard-reload.cpp $(pkg-config --cflags --libs Qt6Quick Qt6Test) -ldl
timeout 90 bwrap --die-with-parent --unshare-all --new-session --cap-drop ALL --ro-bind /usr /usr --ro-bind-try /var/cache/fontconfig /var/cache/fontconfig \
    --symlink usr/lib /lib --symlink usr/lib /lib64 --ro-bind /etc /etc --proc /proc --dev /dev \
    --ro-bind "$app" /app --ro-bind "$base/probe.so" /probe.so --bind "$base" /work \
    --bind "$base/storage" /var/tmp --bind "$base/storage" /tmp --chdir /work/home \
    /usr/bin/env -i HOME=/work/home XDG_STATE_HOME=/work/state \
    XDG_CACHE_HOME=/work/cache XDG_CONFIG_HOME=/work/config XDG_DATA_HOME=/work/data XDG_RUNTIME_DIR=/work/run TMPDIR=/work/run \
    PATH=/usr/bin LANG=en_US.UTF-8 HICS_FM_TTL_SPACE=3600 QT_QPA_PLATFORM=offscreen QT_QUICK_BACKEND=software LD_PRELOAD=/probe.so /app \
    >"$base/hard-reload.log" 2>&1 || { echo "hard-reload exited $?" >&2; tail -30 "$base/hard-reload.log" >&2; exit 1; }
if grep -E 'hics-fm-qml:|Ambiguous shortcut' "$base/hard-reload.log" >&2; then
    exit 1
fi
for selected in 0 1; do
    [[ $(grep -Fxc "view_cache space selected=$selected hit-miss-hit" "$base/hard-reload.log") == 1 ]]
    [[ $(grep -Exc "hard-reload selected=$selected samples=[1-9][0-9]* bytes=[0-9]+" "$base/hard-reload.log") == 1 ]]
done
for stage in preview dismissed; do
    [[ $(grep -c "^batch $stage samples=1 " "$base/hard-reload.log") == 1 ]]
done
for mark in control empty single batch; do
    [[ $(grep -Fxc "verified hard-reload $mark" "$base/hard-reload.log") == 1 ]]
    test -s "$base/$mark.png"
done
[[ $(find "$base/home" -mindepth 1 -printf '%P\n' | LC_ALL=C sort) == $'a.txt\nb.txt' ]]
[[ $(stat -c "%d:%i:%s:%y" "$base"/home/{a,b}.txt) == "$before" ]]
printf 'alpha\n' | cmp - "$base/home/a.txt"
printf 'beta\n' | cmp - "$base/home/b.txt"
echo 'PASS keyboard 45 hard reload empty single and batch separation'
