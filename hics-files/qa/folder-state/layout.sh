#!/usr/bin/env bash
set -euo pipefail
binary=$(realpath "$1")
d=$(realpath -m "$2")
umask 077
mkdir "$d"
g++ -shared -fPIC -o "$d/probe.so" qa/folder-state/layout.cpp $(pkg-config --cflags --libs Qt6Quick Qt6Test Qt6DBus)
daemon=$(realpath qa/folder-state/notifications.py)
modes=(orthodox spatial)
if [[ ${3:-} == sleep ]];then modes=(sleep);fi
if [[ ${3:-} == notifications ]];then modes=(open undo);fi
for mode in "${modes[@]}";do
    base="$d/$mode"
    mkdir -p "$base"/{home/{A,B,C},run,config,data,cache,state}
    printf "first data" >"$base/home/A/first"
    touch "$base/home/B/second" "$base/home/C/third"
    cd "$base/home"
    flags=()
    launch=(env LD_PRELOAD="$d/probe.so" "$binary")
    if [[ $mode == sleep ]];then
        for i in {1..160};do printf 'payload %d' "$i" >"A/item-$i";done
        flags+=(SLEEP_TEST=1)
        launch=(bash -c 'export DBUS_SYSTEM_BUS_ADDRESS="$DBUS_SESSION_BUS_ADDRESS"; unset DBUS_SESSION_BUS_ADDRESS; LD_PRELOAD="$1" exec "$2"' _ "$d/probe.so" "$binary")
    fi
    if [[ $mode == open || $mode == undo ]];then launch=(python3 -B "$daemon" "$d/probe.so" "$binary");fi
    if [[ $mode == spatial ]];then flags+=(SPATIAL_TEST=1);fi
    timeout 40 env -i HOME="$PWD" XDG_CONFIG_HOME="$base/config" XDG_CACHE_HOME="$base/cache" \
      XDG_DATA_HOME="$base/data" XDG_STATE_HOME="$base/state" XDG_RUNTIME_DIR="$base/run" TMPDIR="$base/run" \
      PATH=/usr/bin LANG=ru_RU.UTF-8 QT_QPA_PLATFORM=offscreen QT_QUICK_BACKEND=software \
      FIXTURE="$base" "${flags[@]}" dbus-run-session -- "${launch[@]}"
    if [[ $mode == undo ]];then
        test ! -e B/first && test -s A/first || exit 1
    elif [[ $mode != spatial ]];then
        for entry in A/*;do cmp "$entry" "B/${entry#A/}";done
    else
        python3 - "$base" <<'PY'
from pathlib import Path
import sys
p=Path(sys.argv[1])
if len({int((p/key).read_text()) for key in "ABC"}) != 3:
    raise SystemExit("not three independent processes")
PY
    fi
done
