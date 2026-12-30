#!/usr/bin/env bash
# REQ-KBD-001. No external desktop session or user profile.
set -euo pipefail
umask 077
app=$(realpath -e "$1")
mkdir -- "$2"
out=$(realpath -e "$2")
export TMPDIR="$out"
g++ -std=c++20 -Wall -Wextra -Werror -shared -fPIC -o "$out/probe.so" qa/keyboard/menu-options.cpp \
    $(pkg-config --cflags --libs Qt6Quick Qt6Test)
failed=0
while IFS='|' read -r name menu setting section; do
    work="$out/$name"
    mkdir "$work"
    mkdir -p "$work"/{home,run,config,state,cache,data,storage}
    chmod 1777 "$work/storage"
    export TMPDIR="$work/run"
    python3 -B scripts/view_profile.py "$work/config"
    timeout -k 3 60 bwrap --die-with-parent --unshare-all --new-session --cap-drop ALL \
        --ro-bind /usr /usr --ro-bind-try /var/cache/fontconfig /var/cache/fontconfig \
        --symlink usr/lib /lib --symlink usr/lib /lib64 --ro-bind /etc /etc --proc /proc --dev /dev \
        --ro-bind "$app" /app --ro-bind "$out/probe.so" /probe.so --bind "$work" /work \
        --bind "$work/storage" /var/tmp --bind "$work/storage" /tmp --chdir /work/home \
        /usr/bin/env -i MENU_PATH="$menu" MENU_SETTING="$setting" HICS_FM_UI_LANGUAGE=en HOME=/work/home XDG_STATE_HOME=/work/state XDG_CACHE_HOME=/work/cache \
        XDG_CONFIG_HOME=/work/config XDG_DATA_HOME=/work/data XDG_RUNTIME_DIR=/work/run \
        TMPDIR=/work/run PATH=/usr/bin LANG=en_US.UTF-8 QT_QPA_PLATFORM=offscreen \
        QT_QUICK_BACKEND=software LD_PRELOAD=/probe.so /app >"$work/probe.log" 2>&1 ||
        { tail -15 "$work/probe.log" >&2; failed=1; continue; }
    if grep -E 'hics-fm-qml:|Ambiguous shortcut|^FAIL ' "$work/probe.log" >&2 ||
       ! grep -Fx "PASS menu $setting" "$work/probe.log" ||
       ! python3 -B - "$work/config/hics-fm/config.toml" "$section" "$setting" <<'PY'
import sys, tomllib
with open(sys.argv[1], 'rb') as config:
    actual = tomllib.load(config)[sys.argv[2]]
key, value = sys.argv[3].split(' = ')
if actual[key] != int(value):
    raise SystemExit(f"Wrong saved {key}: {actual[key]}")
PY
    then failed=1; fi
done <<'CASES'
scroll|View options>Selection scrolling>800 px/s|autoscroll_max_px_s = 800|interaction
drag|View options>Open folders on drag>900 ms|drag_open_folder_ms = 900|interaction
theme|View options>Accessibility>Color scheme>Dark|theme_mode = 2|a11y
scale|View options>Accessibility>UI scale>125%|ui_scale = 125|a11y
CASES
exit "$failed"
