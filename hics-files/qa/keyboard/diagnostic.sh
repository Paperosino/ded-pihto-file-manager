#!/usr/bin/env bash
# REQ-KBD-001. No external desktop session or user profile.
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
echo "version = 999" >"$work/config/hics-fm/config.toml"
g++ -std=c++20 -Wall -Wextra -Werror -shared -fPIC -o "$out/probe.so" qa/keyboard/diagnostic.cpp \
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
   [[ $(grep -Fxc 'diagnostic verified' "$out/probe.log") != 1 ]]; then
    tail -30 "$out/probe.log" >&2
    exit 1
fi
echo "PASS preferences details Tab Backtab"
