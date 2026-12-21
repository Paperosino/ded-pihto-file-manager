#!/usr/bin/env bash
set -euo pipefail
umask 077
app=$(realpath "$1")
out=$(realpath -m "$2")
mkdir "$out"
g++ -std=c++20 -shared -fPIC -Wall -Wextra -Werror -o "$out/probe.so" qa/file-inspection/probe.cpp $(pkg-config --cflags --libs Qt6Quick Qt6Test)
cd "$out"
crc=$(python3 - <<'PY'
from pathlib import Path
data=bytes(range(256))*1025
Path('original').write_bytes(data)
c=0xffffffff
for byte in data:
    c ^= byte
    for bit in range(8):
        c=(c>>1) ^ (0x82f63b78 if c&1 else 0)
print(f"{c^0xffffffff:08x}")
PY
)
for mode in shared narrow independent; do
    mkdir -p "$mode"/{home,run,config,data,cache,state}
    (
        cd "$mode"
        flags=()
        if [[ $mode == independent ]];then
            cp --reflink=never ../original home/data.bin
        else
            cp --reflink=always ../original home/data.bin
            flags+=(SHARED=1)
        fi
        if [[ $mode == narrow ]];then flags+=(KEYBOARD=1 NARROW=1);fi
        LC_ALL=C filefrag -sv home/data.bin >extents.txt
        if [[ $mode == independent ]];then
            if grep -qw shared extents.txt;then exit 2;fi
        else
            grep -qw shared extents.txt
        fi
        timeout 30 env -i HOME="$PWD/home" XDG_CONFIG_HOME="$PWD/config" XDG_CACHE_HOME="$PWD/cache" \
            XDG_DATA_HOME="$PWD/data" XDG_STATE_HOME="$PWD/state" XDG_RUNTIME_DIR="$PWD/run" TMPDIR="$PWD/run" \
            PATH=/usr/bin LANG=ru_RU.UTF-8 QT_QPA_PLATFORM=offscreen QT_QUICK_BACKEND=software \
            EXPECTED="$crc" "${flags[@]}" dbus-run-session -- env LD_PRELOAD="$out/probe.so" "$app"
        cmp ../original home/data.bin
        test -s checksum.png
    )
done
