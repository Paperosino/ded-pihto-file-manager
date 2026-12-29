#!/usr/bin/env bash
# REQ-KBD-001 §13 #76. Observe the actual link bytes inside the private mount namespace.
set -euo pipefail
umask 077
kind=${3:-symbolic}
case "$kind" in
    symbolic) marker='PASS keyboard Ctrl+Alt+L four literal link targets' ;;
    hard) marker='PASS keyboard copyTo hard link and inode' ;;
    *) echo "expected symbolic or hard" >&2; exit 2 ;;
esac
app=$(realpath "$1")
base=$(realpath -m "$2")
mkdir "$base"
export TMPDIR="$base"
fixture="$base/profile"
mkdir -p "$fixture"/{home,run,cache,config,data,state,storage}
chmod 1777 "$fixture/storage"
python3 -B scripts/view_profile.py "$fixture/config"
g++ -shared -fPIC -o "$base/probe.so" qa/keyboard/create-link.cpp \
    $(pkg-config --cflags --libs Qt6Quick Qt6Test)
log="$base/create-link.log"
timeout 90 bwrap --die-with-parent --unshare-all --new-session --cap-drop ALL \
    --ro-bind /usr /usr --ro-bind-try /var/cache/fontconfig /var/cache/fontconfig \
    --symlink usr/lib /lib --symlink usr/lib /lib64 --ro-bind /etc /etc --proc /proc --dev /dev \
    --ro-bind "$app" /app --ro-bind "$base/probe.so" /probe.so \
    --ro-bind "$PWD/qa/keyboard/create-link.py" /oracle.py --bind "$fixture" /work \
    --bind "$fixture/storage" /var/tmp --bind "$fixture/storage" /tmp --chdir /work/home \
    /usr/bin/env -i LINK_KIND="$kind" HOME=/work/home XDG_STATE_HOME=/work/state XDG_CACHE_HOME=/work/cache \
    XDG_CONFIG_HOME=/work/config XDG_DATA_HOME=/work/data XDG_RUNTIME_DIR=/work/run \
    TMPDIR=/work/run PATH=/usr/bin LANG=en_US.UTF-8 QT_QPA_PLATFORM=offscreen \
    QT_QUICK_BACKEND=software /usr/bin/python3 -B /oracle.py >"$log" 2>&1 || {
        code=$?
        tail -30 "$log" >&2
        exit "$code"
    }
if grep -E 'hics-fm-qml:|Ambiguous shortcut' "$log" >&2 || [[ $(grep -Fxc "$marker" "$log") != 1 ]]; then
    tail -30 "$log" >&2
    exit 1
fi
printf '%s\n' "$marker"
