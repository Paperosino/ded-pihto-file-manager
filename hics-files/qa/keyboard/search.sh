#!/usr/bin/env bash
# REQ-KBD-131, §8.2.5. Search and open a nested directory.
set -euo pipefail
umask 077
app=$(realpath "$1")
base=$(realpath -m "$2")
mkdir "$base"
mkdir "$base"/{home,run,storage}
chmod 1777 "$base/storage"
export TMPDIR="$base/run"
mkdir -p "$base/home/child/"{aaa,needle}
printf "nested\n" >"$base/home/child/needle/nested.txt"
g++ -std=c++20 -ldl -shared -fPIC -o "$base/probe.so" qa/keyboard/search.cpp $(pkg-config --cflags --libs Qt6Quick Qt6Test)
for mode in indexed fallback saved portable; do
    if [[ $mode == portable ]]; then
        # A fresh profile cannot satisfy the check from the Places registry.
        cp "$base/saved/config/hics-fm/searches.toml" "$base/home/result.hicsquery"
    fi
    mkdir "$base/$mode" "$base/$mode"/{config,state,data,cache}
    python3 -B scripts/view_profile.py "$base/$mode/config"
    if [[ $mode == fallback ]]; then
        printf "\n[search.index]\nenabled = false\n" >>"$base/$mode/config/hics-fm/config.toml"
    fi
    timeout 60 bwrap --die-with-parent --unshare-all --new-session --ro-bind /usr /usr --ro-bind-try /var/cache/fontconfig /var/cache/fontconfig \
        --symlink usr/lib /lib --symlink usr/lib /lib64 --ro-bind /etc /etc --proc /proc --dev /dev \
        --ro-bind "$app" /app --ro-bind "$base/probe.so" /probe.so --bind "$base" /work \
        --bind "$base/storage" /var/tmp --bind "$base/storage" /tmp --chdir /work/home \
        /usr/bin/env -i HOME=/work/home CASE="$mode" XDG_STATE_HOME=/work/"$mode"/state \
        XDG_CACHE_HOME=/work/"$mode"/cache XDG_CONFIG_HOME=/work/"$mode"/config XDG_DATA_HOME=/work/"$mode"/data XDG_RUNTIME_DIR=/work/run TMPDIR=/work/run \
        PATH=/usr/bin LANG=en_US.UTF-8 QT_QPA_PLATFORM=offscreen QT_QUICK_BACKEND=software LD_PRELOAD=/probe.so /app \
        >"$base/$mode.log" 2>&1 || { tail -20 "$base/$mode.log" >&2; exit 1; }
    if grep -E 'hics-fm-qml:|Ambiguous shortcut' "$base/$mode.log" >&2; then
        exit 1
    fi
    grep -E "^PASS $mode " "$base/$mode.log"
done
test ! -e "$base/home/result.hicsquery"
test ! -e "$base/home/renamed.hicsquery"
cmp "$base/saved/config/hics-fm/searches.toml" "$base/portable/data/Trash/files/renamed.hicsquery"
grep -Fxq 'Path=/work/home/renamed.hicsquery' "$base/portable/data/Trash/info/renamed.hicsquery.trashinfo"
printf 'nested\n' | cmp - "$base/home/child/needle/nested.txt"
python3 -B - "$base/saved/config/hics-fm/searches.toml" <<'PY'
import sys
import tomllib
from pathlib import Path
row, = tomllib.loads(Path(sys.argv[1]).read_text())["search"]
assert row["name"] == "my collection" and row["query"] == "needle"
assert row["show_in_places"] is True and row["scope"] == "subtree:/work/home"
PY
