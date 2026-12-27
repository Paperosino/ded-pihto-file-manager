#!/usr/bin/env bash
set -euo pipefail
binary=$(realpath "$1")
d=$(realpath -m "$2")
umask 077
mkdir "$d"
mkdir "$d"/{home,run,config,data,cache}
mkdir "$d/home/Templates"
printf '# Project\nПривет!\0tail\n' > "$d/original"
cp "$d/original" "$d/home/Templates/Note.md"
python3 -B scripts/view_profile.py "$d/config"
g++ -shared -fPIC -o "$d/probe.so" qa/file-actions/probe.cpp $(pkg-config --cflags --libs Qt6Quick Qt6Test)
cd "$d/home"
for mode in "${@:3}"; do
    if [[ $mode == group ]]; then
        mv Templates "$d/unselected"
        for n in {0..4}; do printf '%s.txt' "$n" > "$n.txt"; done
    elif [[ $mode == template-conflict ]]; then
        printf 'existing file\n' > "$d/keep"
        cp "$d/keep" new.md
    elif [[ $mode == template-swap ]]; then
        printf 'replacement\n' > other
    fi
    timeout 32 env -i HOME="$PWD" XDG_CONFIG_HOME="$d/config" XDG_CACHE_HOME="$d/cache" \
      XDG_DATA_HOME="$d/data" XDG_RUNTIME_DIR="$d/run" TMPDIR="$d/run" PATH=/usr/bin LANG=ru_RU.UTF-8 \
      QT_QPA_PLATFORM=offscreen QT_QUICK_BACKEND=software LD_PRELOAD="$d/probe.so" \
      FILES_ACTION_CASE="$mode" FILES_ACTION_FRAME="$d/$mode.png" FILES_PICKER_FRAME="$d/$mode-menu.png" "$binary"
    test -s "$d/$mode.png"
    case "$mode" in
      group)
        test ! -e box
        for n in {0..4}; do test "$(cat "$n.txt")" = "$n.txt"; done
        ;;
      template)
        cmp "$d/original" new.md
        cmp "$d/original" Templates/Note.md
        test ! new.md -ef Templates/Note.md
        ;;
      template-conflict)
        cmp "$d/keep" new.md
        cmp "$d/original" Templates/Note.md
        ;;
      template-swap)
        cmp "$d/original" old.md
        cmp other Templates/Note.md
        test ! -e new.md
        ;;
      enable|disable|verify)
        python3 -B - "$d/config/hics-fm/config.toml" "$mode" <<'PY'
import sys, tomllib
with open(sys.argv[1], 'rb') as f:
    config = tomllib.load(f)
if config['storage']['auto_mount_removable'] is not (sys.argv[2] == 'enable'):
    raise SystemExit('wrong saved automount state')
PY
        ;;
      *) exit 2 ;;
    esac
    echo "PASS file action $mode"
done
