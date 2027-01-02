#!/usr/bin/env bash
set -euo pipefail
binary=$(realpath "$1")
base=$(realpath -m "$2")
umask 077
mkdir "$base"
g++ -shared -fPIC -o "$base/probe.so" qa/archive-extract/probe.cpp $(pkg-config --cflags --libs Qt6Quick Qt6Test)
for mode in damaged cancel navigation; do
    d="$base/$mode"
    mkdir -p "$d"/{home,run,config,data,state}
    python3 -B scripts/view_profile.py "$d/config"
    (
        cd "$d/home"
        python3 - "$mode" <<'PY'
from pathlib import Path
from zipfile import ZipFile
import sys
p=Path("bundle.zip")
bad=sys.argv[1]=="damaged"
with ZipFile(p,"w") as archive:
    archive.writestr("first",b"prefix")
    if bad:
        for i in range(1,4):
            archive.writestr(f"bad{i}.txt",b"test-CRC")
    else:
        # Keep navigation observable after the first coalesced progress update.
        for i in range(7500 if sys.argv[1] == "navigation" else 2500):
            archive.writestr(f"ok{i}.txt",str(i))
    archive.writestr("last",b"suffix")
if bad:
    p.write_bytes(p.read_bytes().replace(b"test-CRC",b"fail-CRC"))
PY
        timeout 55 env -i HOME="$PWD" CASE="$mode" D="$d" XDG_STATE_HOME="$d/state" XDG_CONFIG_HOME="$d/config" XDG_DATA_HOME="$d/data" XDG_RUNTIME_DIR="$d/run" TMPDIR="$d/run" PATH=/usr/bin LANG=ru_RU.UTF-8 QT_QPA_PLATFORM=offscreen QT_QUICK_BACKEND=software LD_PRELOAD="$base/probe.so" "$binary"
        test -z "$(find . -name '*.partial' -print -quit)"
        if [[ $mode == navigation ]];then
            test "$(cat bundle/last)" = suffix
            test "$(find bundle -type f | wc -l)" = 7502
        else
            test ! -e bundle
            test "$(cat "$d/data/Trash/files"/.hics-extract-*.partial/first)" = prefix
            if [[ $mode == damaged ]];then
                test "$(cat "$d/data/Trash/files"/.hics-extract-*.partial/last)" = suffix
                test -z "$(find "$d/data/Trash/files" -name 'bad*' -print -quit)"
            fi
        fi
    )
    echo "PASS graphical extraction $mode"
done
