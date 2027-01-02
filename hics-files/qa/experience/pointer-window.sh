#!/usr/bin/env bash
# Synthetic home, isolated settings and no host session bus.
set -euo pipefail
umask 077
ulimit -c 0
app=$(realpath -e "$1")
out=$(realpath -m "$2")
mkdir "$out"
export TMPDIR="$out"
g++ -std=c++20 -shared -fPIC -Wall -Wextra -Werror qa/experience/pointer-window.cpp \
-o "$out/probe.so" $(pkg-config --cflags --libs Qt6Quick Qt6Test)
sha256sum "$app" "$out/probe.so" >"$out/inputs.sha256"
d="$out/KDE"
mkdir -p "$d"/{home,run,config,data,cache,state/hics,storage}
chmod 1777 "$d/storage"
mkdir "$d/home"/{alpha,beta,charlie,delta,echo}
touch "$d/home/z.txt"
python3 -B scripts/view_profile.py "$d/config" --name-order
if ! timeout 60 bwrap --die-with-parent --unshare-all --new-session --cap-drop ALL \
    --ro-bind /usr /usr --ro-bind-try /var/cache/fontconfig /var/cache/fontconfig \
    --symlink usr/lib /lib --symlink usr/lib /lib64 --ro-bind /etc /etc --proc /proc --dev /dev \
    --ro-bind "$app" /app --ro-bind "$out/probe.so" /probe.so --bind "$d" /work \
    --bind "$d/storage" /var/tmp --bind "$d/storage" /tmp --chdir /work/home \
    /usr/bin/env -i HOME=/work/home XDG_STATE_HOME=/work/state XDG_CACHE_HOME=/work/cache \
    XDG_CONFIG_HOME=/work/config XDG_DATA_HOME=/work/data XDG_RUNTIME_DIR=/work/run TMPDIR=/work/run \
    XDG_CURRENT_DESKTOP=KDE \
    QT_FORCE_STDERR_LOGGING=1 PATH=/usr/bin LANG=en_US.UTF-8 \
    QT_QPA_PLATFORM=offscreen QT_QUICK_BACKEND=software LD_PRELOAD=/probe.so /app >"$d/probe.log" 2>&1 ||
    grep -E 'hics-fm-qml:|Ambiguous shortcut|ReferenceError:|TypeError:|Binding loop|^FAIL ' "$d/probe.log" ||
    ! grep -F "PASS pointer " "$d/probe.log"; then
    tail -6 "$d/probe.log"
    exit 1
fi
sha256sum --check --status "$out/inputs.sha256"
