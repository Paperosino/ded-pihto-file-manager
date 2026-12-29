#!/usr/bin/env bash
set -euo pipefail
umask 077
app=$(realpath "$1")
base=$(realpath -m "$2")
case "$(findmnt -no FSTYPE -T "$(dirname "$base")")" in tmpfs|ramfs|"") exit 1 ;; esac
cd "$(dirname "$0")/../.."
mkdir "$base"
sha256sum -- "$app" > "$base/app.sha256"
export TMPDIR="$base"
g++ -std=c++20 -shared -fPIC qa/restore-progress/probe.cpp -o "$base/probe.so" \
    $(pkg-config --cflags --libs Qt6Quick Qt6Test) -ldl
printf 'keep me\n' >"$base/payload"
printf '[Trash Info]\nPath=/work/home/probe\nDeletionDate=2025-01-01T00:00:00\n' >"$base/info"
for mode in button escape; do
    d="$base/$mode"
    mkdir -p "$d"/{home/folder,run,cache,config,state,storage,data/Trash/{files,info}}
    chmod 1777 "$d/storage"
    python3 -B scripts/view_profile.py "$d/config"
    cp "$base/payload" "$d/data/Trash/files/probe"
    cp "$base/info" "$d/data/Trash/info/probe.trashinfo"
    timeout --kill-after=3 35 bwrap --die-with-parent --unshare-all --new-session \
        --ro-bind /usr /usr --ro-bind-try /var/cache/fontconfig /var/cache/fontconfig \
        --symlink usr/lib /lib --symlink usr/lib /lib64 --ro-bind /etc /etc --proc /proc --dev /dev \
        --ro-bind "$app" /app --ro-bind "$base/probe.so" /probe.so \
        --bind "$d" /work \
        --bind "$d/storage" /var/tmp --bind "$d/storage" /tmp --chdir /work/home \
        /usr/bin/env -i HOME=/work/home XDG_STATE_HOME=/work/state XDG_CACHE_HOME=/work/cache \
        XDG_CONFIG_HOME=/work/config XDG_DATA_HOME=/work/data XDG_RUNTIME_DIR=/work/run TMPDIR=/work/run \
        QT_FORCE_STDERR_LOGGING=1 PATH=/usr/bin LANG=en_US.UTF-8 QT_QPA_PLATFORM=offscreen \
        QT_QUICK_BACKEND=software HICS_FM_DISABLE_IO_URING=1 MODE="$mode" LD_PRELOAD=/probe.so /app \
        >"$d/probe.log" 2>&1 || { tail -30 "$d/probe.log" >&2; exit 1; }
    test "$(grep -c '^UX003 ' "$d/probe.log")" = 1
    grep "^UX003 restore $mode " "$d/probe.log"
    test "$(grep -Fxc 'ACK restore stop while reading' "$d/probe.log")" = 1
    test -s "$d/stopping.png"
    grep -Fxq 'PASS restore cancellation' "$d/probe.log"
    if grep -E 'hics-fm-qml:|Ambiguous shortcut' "$d/probe.log" >&2; then exit 1; fi
    cmp "$base/payload" "$d/data/Trash/files/probe"
    cmp "$base/info" "$d/data/Trash/info/probe.trashinfo"
    test ! -e "$d/home/probe" && test ! -L "$d/home/probe" || exit 1
    echo "PASS restore cancellation $mode"
done
sha256sum --check --status "$base/app.sha256"
