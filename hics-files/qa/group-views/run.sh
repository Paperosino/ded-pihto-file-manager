#!/usr/bin/env bash
# Each Qt test has a disposable profile and a private folder tree.
set -euo pipefail
binary=$(realpath "$1")
base=$(realpath -m "$2")
umask 077
mkdir "$base"
for fixture in header tree; do
    profile="$base/$fixture"
    mkdir -p "$profile"/{home,run,config,cache,data,state}
    g++ -shared -fPIC -o "$profile/probe.so" "qa/group-views/$fixture.cpp" $(pkg-config --cflags --libs Qt6Quick Qt6Test)
    (
        cd "$profile/home"
        if [[ "$fixture" == header ]]; then
            python3 - <<'FIXTURE'
import os
from pathlib import Path
for n in range(90):
    path = Path(f'item{n:02}.PNG' if n<40 else f'file{n:02}.txt')
    path.write_bytes(b'plain text sample\n' if n>=40 else b'\x89PNG\r\n\x1a\n')
    os.setxattr(path, 'user.xdg.tags', b'Zebra,Work' if n%2 else b'work')
FIXTURE
        else
            mkdir child
            touch child/hidden.txt a.txt b.txt
        fi
        run_view() {
        timeout 20 env -i "$@" HOME="$PWD" D="$profile" XDG_CONFIG_HOME="$profile/config" \
            XDG_STATE_HOME="$profile/state" XDG_DATA_HOME="$profile/data" XDG_CACHE_HOME="$profile/cache" \
            XDG_RUNTIME_DIR="$profile/run" TMPDIR="$profile/run" PATH=/usr/bin LANG=ru_RU.UTF-8 \
            QT_QPA_PLATFORM=offscreen QT_QUICK_BACKEND=software LD_PRELOAD="$profile/probe.so" "$binary"
        }
        run_view
        if [[ "$fixture" == header ]]; then
            run_view RESTORE_GROUP=1
            g++ -shared -fPIC -o "$profile/fold.so" "$OLDPWD/qa/group-views/fold.cpp" $(pkg-config --cflags --libs Qt6Quick Qt6Test)
            mv "$profile/fold.so" "$profile/probe.so"
            run_view
            run_view RESTORE_FOLD=1
        fi
    )
done
