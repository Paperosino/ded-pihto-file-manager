#!/usr/bin/env bash
# REQ-KBD-001. No external desktop session or user profile.
set -euo pipefail
umask 077
app=$(realpath -e "$1")
mkdir -- "$2"
out=$(realpath -e "$2")
export TMPDIR="$out"
g++ -std=c++20 -Wall -Wextra -Werror -shared -fPIC -o "$out/probe.so" qa/keyboard/panel-actions.cpp \
    $(pkg-config --cflags --libs Qt6Quick Qt6Test)
failed=0
shift 2
if (( !$# )); then set -- consent properties permissions restore conflict purge empty; fi
for name; do
    case "$name" in consent|dismiss|properties|permissions|restore|conflict|purge|empty) ;; *) exit 2 ;; esac
    work="$out/$name"
    mkdir "$work"
    mkdir -p "$work"/{home,run,cache,config,data,state,storage}
    chmod 1777 "$work/storage"
    export TMPDIR="$work/run"
    if [[ $name != consent && $name != dismiss ]]; then python3 -B scripts/view_profile.py "$work/config"; fi
    case "$name" in
        properties|permissions)
            printf 123456789 >"$work/home/a.txt"
            chmod 1600 "$work/home/a.txt" ;;
        restore|conflict|purge|empty)
            mkdir -p "$work/data/Trash"/{files,info}
            printf 123456789 >"$work/data/Trash/files/a.txt"
            printf '[Trash Info]\nPath=/work/home/a.txt\nDeletionDate=2025-01-01T10:00:00\n' >"$work/data/Trash/info/a.txt.trashinfo"
            if [[ $name == conflict ]]; then printf occupied >"$work/home/a.txt"; fi
            if [[ $name == empty ]]; then
                printf second >"$work/data/Trash/files/b.txt"
                sed 's@/a.txt@/b.txt@' "$work/data/Trash/info/a.txt.trashinfo" >"$work/data/Trash/info/b.txt.trashinfo"
            fi ;;
    esac
    timeout -k 3 60 bwrap --die-with-parent --unshare-all --new-session --cap-drop ALL \
        --ro-bind /usr /usr --ro-bind-try /var/cache/fontconfig /var/cache/fontconfig \
        --symlink usr/lib /lib --symlink usr/lib /lib64 --ro-bind /etc /etc --proc /proc --dev /dev \
        --ro-bind "$app" /app --ro-bind "$out/probe.so" /probe.so --bind "$work" /work \
        --bind "$work/storage" /var/tmp --bind "$work/storage" /tmp --chdir /work/home \
        /usr/bin/env -i PANEL_CASE="$name" HICS_FM_UI_LANGUAGE=en HOME=/work/home XDG_STATE_HOME=/work/state XDG_CACHE_HOME=/work/cache \
        XDG_CONFIG_HOME=/work/config XDG_DATA_HOME=/work/data XDG_RUNTIME_DIR=/work/run \
        TMPDIR=/work/run PATH=/usr/bin LANG=en_US.UTF-8 QT_QPA_PLATFORM=offscreen \
        QT_QUICK_BACKEND=software LD_PRELOAD=/probe.so /app >"$work/probe.log" 2>&1 ||
        { tail -15 "$work/probe.log" >&2; failed=1; continue; }
    if grep -E 'hics-fm-qml:|Ambiguous shortcut|^FAIL ' "$work/probe.log" >&2 ||
       ! grep -Fx "PASS panel $name" "$work/probe.log"; then failed=1; fi
    if [[ $name =~ ^(restore|conflict|purge|empty)$ ]]; then
        python3 -B - "$work" "$name" <<'PYTHON' || failed=1
from pathlib import Path
import sys
root, mode = Path(sys.argv[1]), sys.argv[2]
expected = {'restore': {'a.txt': b'123456789'},
            'conflict': {'a.txt': b'occupied', 'a (restored).txt': b'123456789'}}.get(mode, {})
if {p.name: p.read_bytes() for p in (root/'home').iterdir()} != expected:
    raise SystemExit(f"{mode}: unexpected restored files")
for folder in ('files', 'info'):
    if any((root/'data/Trash'/folder).iterdir()):
        raise SystemExit(f"{mode}: leftover {folder}")
PYTHON
    fi
    if [[ $name == consent ]]; then
        python3 -B - "$work/config/hics-fm/config.toml" <<'PY' || failed=1
import sys, tomllib
with open(sys.argv[1], 'rb') as profile:
    if tomllib.load(profile)['telemetry']['enabled'] is not False:
        raise SystemExit("Consent did not persist")
PY
    fi
done
exit "$failed"
