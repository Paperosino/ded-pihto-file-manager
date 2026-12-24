#!/usr/bin/env bash
# Real Qt process with a private profile, offscreen surface and no host bus.
set -euo pipefail
binary=$(realpath "$1")
base=$(realpath -m "$2")
umask 077
mkdir "$base"
for fixture in columns tabs filters; do
    profile="$base/$fixture"
    mkdir -p "$profile"/{home/A,home/B,run,config}
    touch "$profile"/home/{A,B}/name.txt
    if [[ "$fixture" == filters ]]; then touch "$profile"/home/{A,B}/other.TXT; fi
    g++ -shared -fPIC -o "$profile/probe.so" "qa/folder-state/$fixture.cpp" $(pkg-config --cflags --libs Qt6Quick Qt6Test)
    (
        cd "$profile/home"
        for phase in initial restored; do
            extra=()
            if [[ "$phase" == restored ]]; then extra=(RESTART=1); fi
            timeout 20 env -i HOME="$PWD" D="$profile" XDG_CONFIG_HOME="$profile/config" \
                XDG_RUNTIME_DIR="$profile/run" TMPDIR="$profile/run" PATH=/usr/bin LANG=ru_RU.UTF-8 \
                QT_QPA_PLATFORM=offscreen QT_QUICK_BACKEND=software LD_PRELOAD="$profile/probe.so" \
                "${extra[@]}" "$binary" | tee "$profile/$phase.log"
            test -s "$profile/config/hics-fm/views.json"
            if [[ "$fixture" == tabs && "$phase" == initial ]]; then
                python3 - "$profile/config/hics-fm/views.json" <<'PYTHON'
import json, sys
from pathlib import Path
session = json.loads(Path(sys.argv[1]).read_bytes())["paneSession"]
views = session["tab_views"]
if session["tabs"][0] != 3 or views[1] != ["icons", 4] or views[3] != ["list", 1]:
    raise SystemExit(f"Wrong tab settings before restart: {views!r}")
PYTHON
            fi
            grep -Fxq "PASS folder-state $fixture $phase" "$profile/$phase.log"
        done
    )
done
python3 -B qa/folder-state/checkpoint.py "$binary" "$base/checkpoint"
