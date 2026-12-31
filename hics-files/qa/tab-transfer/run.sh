#!/usr/bin/env bash
# Pass the real QDrag offer between two isolated instances. Only the compositor
# routing is simulated. The session bus and both applications are real.
set -euo pipefail
binary=$(realpath "$1")
base=$(realpath -m "$2")
umask 077
mkdir "$base"
for role in source target; do
    mkdir -p "$base/$role"/{home,run,config,data,cache}
    python3 -B scripts/view_profile.py "$base/$role/config"
done
printf 'source' >"$base/source/home/marker #1"
printf 'target' >"$base/target/home/other"
g++ -shared -fPIC -o "$base/probe.so" qa/tab-transfer/probe.cpp $(pkg-config --cflags --libs Qt6Quick Qt6Test)
timeout 40 dbus-run-session -- bash -eu -c '
base=$1
launch() (
    d="$base/$1"
    cd "$d/home"
    exec env -i HOME="$PWD" XDG_CONFIG_HOME="$d/config" XDG_CACHE_HOME="$d/cache" \
      XDG_DATA_HOME="$d/data" XDG_RUNTIME_DIR="$d/run" TMPDIR="$d/run" PATH=/usr/bin LANG=ru_RU.UTF-8 \
      DBUS_SESSION_BUS_ADDRESS="$DBUS_SESSION_BUS_ADDRESS" HICS_HANDOFF="$base" HICS_ROLE="$1" \
      QT_QPA_PLATFORM=offscreen QT_QUICK_BACKEND=software LD_PRELOAD="$base/probe.so" "$2" --new-window
)
launch target "$2" &
receiver=$!
launch source "$2" &
sender=$!
wait "$receiver"
touch "$base/receiver-exited"
wait "$sender"
' _ "$base" "$binary"
test ! -e "$base/target/home/marker #1"
test "$(cat "$base/source/home/marker #1")" = source
test -s "$base/transfer.png"
test -s "$base/returned.png"
printf 'PASS tab drag: two instances, URI transfer, origin retained, no file mutation\n'
