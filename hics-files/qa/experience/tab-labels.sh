#!/usr/bin/env bash
# F09/G09. Two launches sharing a disposable profile.
set -euo pipefail
umask 077
[[ $# == 2 && -f $1 && -x $1 ]] || { echo "usage: $0 APP NEW_OUTPUT" >&2; exit 2; }
app=$(realpath -e "$1")
case "$(findmnt -n -T "$(dirname -- "$2")" -o FSTYPE)" in
    ""|tmpfs|ramfs) echo "need a disk-backed parent" >&2; exit 1 ;;
esac
mkdir -- "$2"
out=$(realpath -e "$2")
mkdir -p "$out"/{home,run,cache,config,data,state,storage}
for name in 'Мои фото' Ёж 50% %20 '#' 😀 A/common/Фото B/common/Фото; do
    mkdir -p "$out/home/$name"
    printf '%s' "$name" >"$out/home/$name/marker"
done
chmod 1777 "$out/storage"
export TMPDIR="$out/run"
python3 -B scripts/view_profile.py "$out/config"
g++ -std=c++20 -shared -fPIC -o "$out/probe.so" qa/experience/tab-labels.cpp \
    $(pkg-config --cflags --libs Qt6Quick Qt6Test)
timeout 105 bwrap --die-with-parent --unshare-all --new-session --cap-drop ALL \
    --ro-bind /usr /usr --ro-bind-try /var/cache/fontconfig /var/cache/fontconfig \
    --symlink usr/lib /lib --symlink usr/lib /lib64 --ro-bind /etc /etc --proc /proc --dev /dev \
    --ro-bind "$app" /app --ro-bind "$out/probe.so" /probe.so --bind "$out" /work \
    --bind "$out/storage" /var/tmp --bind "$out/storage" /tmp --chdir /work/home \
    /usr/bin/env -i HOME=/work/home XDG_STATE_HOME=/work/state XDG_CACHE_HOME=/work/cache \
    XDG_CONFIG_HOME=/work/config XDG_DATA_HOME=/work/data XDG_RUNTIME_DIR=/work/run \
    TMPDIR=/work/run PATH=/usr/bin LANG=en_US.UTF-8 QT_QPA_PLATFORM=offscreen \
    QT_QUICK_BACKEND=software python3 -B - 9>&- <<'PY'
import json
import os
from pathlib import Path
import subprocess

root = Path("/work")
for phase in ("create", "restore"):
    log = root / (phase + ".log")
    with log.open("xb") as stream:
        result = subprocess.run(["/app"], env=dict(os.environ, LD_PRELOAD="/probe.so", SESSION_STEP=phase),
                                stdout=stream, stderr=subprocess.STDOUT, timeout=40)
    text = log.read_text(errors="replace")
    if result.returncode or text.count("PASS tab labels " + phase) != 1 or any(
            flag in text for flag in ("hics-fm-qml:", "Binding loop", "Ambiguous shortcut")):
        raise RuntimeError(text[-1300:])
    tabs = json.loads((root / "config/hics-fm/views.json").read_text())["paneSession"]["tabs"]
    if tabs != [1, ["file:///work/home", "file:///work/home/%2520"]]:
        raise RuntimeError(tabs)
    print(text.strip())
PY
