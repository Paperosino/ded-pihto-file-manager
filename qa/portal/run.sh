#!/usr/bin/env bash
set -euo pipefail
binary=$(realpath "$1")
base=$(realpath -m "$2")
mock=$(realpath qa/portal/mock.py)
umask 077
mkdir "$base"
g++ -std=c++17 -shared -fPIC qa/portal/driver.cpp -o "$base/driver.so" $(pkg-config --cflags --libs Qt6Quick Qt6Test)
for mode in native isolated documents; do
mkdir "$base/$mode"
cd "$base/$mode"
root=$PWD
mkdir home run config state data cache
cat >bus.conf <<CONFIG
<busconfig><type>session</type><listen>unix:path=$root/bus</listen><auth>EXTERNAL</auth>
<policy context="default"><allow send_destination="*"/><allow receive_sender="*"/><allow own="*"/></policy>
</busconfig>
CONFIG
command=(dbus-run-session --config-file="$root/bus.conf" -- python3 -B)
if [[ "$mode" == documents ]]; then
    command=(dbus-run-session -- bash "$(dirname "$mock")/documents.sh")
    # Keep Documents FUSE local to this fixture under no_new_privs.
    if grep -Eq "^NoNewPrivs:[[:space:]]+1$" /proc/self/status; then
        command=(unshare --user --map-current-user --mount --propagation private --keep-caps "${command[@]}")
    fi
fi
timeout --kill-after=5s 45s env -i PORTAL_MODE="$mode" HOME="$root/home" XDG_RUNTIME_DIR="$root/run" XDG_STATE_HOME="$root/state" XDG_CONFIG_HOME="$root/config" \
 XDG_DATA_HOME="$root/data" XDG_CACHE_HOME="$root/cache" LANG=ru_RU.UTF-8 PATH=/usr/bin TMPDIR="$root/run" \
 QT_QPA_PLATFORM=offscreen QT_QUICK_BACKEND=software DBUS_SYSTEM_BUS_ADDRESS=unix:path="$root/no-system" \
 "${command[@]}" "$mock" "$binary"
echo "PASS chooser profile $mode"
done
