#!/usr/bin/env bash
set -euo pipefail
umask 077
cd "$(dirname "$0")/../.."
app=$(realpath "$1")
base=$(realpath -m "$2")
mkdir "$base"
case "$(findmnt -no FSTYPE -T "$base")" in tmpfs|ramfs|"") exit 1 ;; esac
export TMPDIR="$base"
g++ -shared -fPIC -Wall -Wextra -Werror -o "$base/probe.so" qa/address-web/rejected.cpp $(pkg-config --cflags --libs Qt6Quick Qt6Test)
for mode in credentials multiple; do
    fixture="$base/$mode"
    mkdir -p "$fixture"/{home,run,cache,config,data,state,storage}
    chmod 1777 "$fixture/storage"
    python3 -B scripts/view_profile.py "$fixture/config"
    printf 'unchanged' >"$fixture/home/anchor"
    timeout --kill-after=3 45 bwrap --die-with-parent --unshare-all --new-session --ro-bind /usr /usr --ro-bind-try /var/cache/fontconfig /var/cache/fontconfig \
        --symlink usr/lib /lib --symlink usr/lib /lib64 --ro-bind /etc /etc --proc /proc --dev /dev \
        --ro-bind "$app" /app --ro-bind "$base/probe.so" /probe.so --bind "$fixture" /work \
        --bind "$fixture/storage" /var/tmp --bind "$fixture/storage" /tmp --chdir /work/home \
        /usr/bin/env -i HOME=/work/home XDG_STATE_HOME=/work/state XDG_CACHE_HOME=/work/cache \
        XDG_CONFIG_HOME=/work/config XDG_DATA_HOME=/work/data XDG_RUNTIME_DIR=/work/run TMPDIR=/work/run \
        QT_FORCE_STDERR_LOGGING=1 PATH=/usr/bin LANG=ru_RU.UTF-8 QT_QPA_PLATFORM=offscreen QT_QUICK_BACKEND=software \
        CASE="$mode" LD_PRELOAD=/probe.so /app \
        >"$fixture/probe.log" 2>&1 || { tail -30 "$fixture/probe.log" >&2; exit 1; }
    printf unchanged | cmp - "$fixture/home/anchor"
    test "$(find "$fixture/home" -maxdepth 1 -type f -printf '%f')" = anchor
    grep -Fxq 'PASS invalid address rejected without launch' "$fixture/probe.log"
    if grep -Eq "probe-private|first[.]invalid|second[.]invalid" "$fixture/probe.log"; then exit 1; fi
    if grep -E 'hics-fm-qml:|Ambiguous shortcut' "$fixture/probe.log" >&2; then exit 1; fi
    echo "PASS rejected address $mode"
done
