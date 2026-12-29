#!/usr/bin/env bash
# REQ-KBD-001 §13, 113 and 114. Coordinator owns qa.lock.
set -euo pipefail
umask 077
app=$(realpath "$1")
base=$(realpath -m "$2")
case "$(findmnt -n -T "$(dirname "$base")" -o FSTYPE)" in
    ""|tmpfs|ramfs) echo "need disk-backed output parent" >&2; exit 1 ;;
esac
mkdir "$base"
mkdir "$base"/{home,run,storage,config,state,data,cache}
chmod 1777 "$base/storage"
export TMPDIR="$base/run"
python3 -B scripts/view_profile.py "$base/config"
mkdir -p "$base/home/a/sub/deep" "$base/home/ab/side"
touch "$base/home/a/sub/deep/leaf" "$base/home/ab/side/other"
ln -s . "$base/home/loop"
g++ -std=c++17 -shared -fPIC -o "$base/probe.so" qa/keyboard/tree-walk.cpp $(pkg-config --cflags --libs Qt6Quick Qt6Test)
sha256sum "$app" "$base/probe.so" > "$base/inputs.sha256"
timeout 60 bwrap --die-with-parent --unshare-all --new-session --ro-bind /usr /usr --ro-bind-try /var/cache/fontconfig /var/cache/fontconfig \
    --symlink usr/lib /lib --symlink usr/lib /lib64 --ro-bind /etc /etc --proc /proc --dev /dev \
    --ro-bind "$app" /app --ro-bind "$base/probe.so" /probe.so --bind "$base" /work \
    --bind "$base/storage" /var/tmp --bind "$base/storage" /tmp --chdir /work/home \
    /usr/bin/env -i HOME=/work/home XDG_STATE_HOME=/work/state \
    XDG_CACHE_HOME=/work/cache XDG_CONFIG_HOME=/work/config XDG_DATA_HOME=/work/data XDG_RUNTIME_DIR=/work/run TMPDIR=/work/run \
    PATH=/usr/bin LANG=en_US.UTF-8 QT_QPA_PLATFORM=offscreen QT_QUICK_BACKEND=software LD_PRELOAD=/probe.so /app 9>&- \
    >"$base/tree-walk.log" 2>&1 || { tail -20 "$base/tree-walk.log" >&2; exit 1; }
if grep -E 'hics-fm-qml:|Ambiguous shortcut' "$base/tree-walk.log" >&2; then
    exit 1
fi
[[ -s "$base/vim-star.png" ]]
[[ $(grep -Fxc "CHECK tree-walk Vim star five directories eight rows" "$base/tree-walk.log") == 1 ]]
grep -Fx "PASS tree-walk Escape subtree all hidden collapse cursor" "$base/tree-walk.log"
