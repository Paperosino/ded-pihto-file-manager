#!/usr/bin/env bash
# REQ-KBD-001 §13 96/98/99
set -euo pipefail
umask 077
repeat_copy=0
marker="PASS vim-keys rectangle shrink mark local return"
if [[ $# == 3 && $3 == --repeat-copy ]]; then
    repeat_copy=1
    marker="PASS vim-keys repeat copy after shifted mark"
elif [[ $# != 2 ]]; then
    echo "usage: $0 APP OUT [--repeat-copy]" >&2
    exit 2
fi
app=$(realpath "$1")
base=$(realpath -m "$2")
mkdir "$base"
mkdir "$base"/{home,run,cache,config,data,state,storage}
chmod 1777 "$base/storage"
export TMPDIR="$base/run"
python3 -B scripts/view_profile.py "$base/config"
mkdir "$base/other"
touch "$base/home"/f{000..095} "$base/other/elsewhere"
g++ -shared -fPIC -o "$base/probe.so" qa/keyboard/vim-keys.cpp $(pkg-config --cflags --libs Qt6Quick Qt6Test)
timeout 90 bwrap --die-with-parent --unshare-all --new-session --ro-bind /usr /usr --ro-bind-try /var/cache/fontconfig /var/cache/fontconfig \
    --symlink usr/lib /lib --symlink usr/lib /lib64 --ro-bind /etc /etc --proc /proc --dev /dev \
    --ro-bind "$app" /app --ro-bind "$base/probe.so" /probe.so --bind "$base" /work \
    --bind "$base/storage" /var/tmp --bind "$base/storage" /tmp --chdir /work/home \
    /usr/bin/env -i HOME=/work/home XDG_STATE_HOME=/work/state \
    XDG_CACHE_HOME=/work/cache XDG_CONFIG_HOME=/work/config XDG_DATA_HOME=/work/data XDG_RUNTIME_DIR=/work/run TMPDIR=/work/run \
    VIM_REPEAT_COPY="$repeat_copy" PATH=/usr/bin LANG=en_US.UTF-8 QT_QPA_PLATFORM=offscreen QT_QUICK_BACKEND=software LD_PRELOAD=/probe.so /app \
    >"$base/vim-keys.log" 2>&1 || { echo "vim-keys exited $?" >&2; tail -30 "$base/vim-keys.log" >&2; exit 1; }
if grep -E 'hics-fm-qml:|Ambiguous shortcut' "$base/vim-keys.log" >&2; then
    exit 1
fi
test "$(grep -Fxc "$marker" "$base/vim-keys.log")" = 1
echo "$marker"
