#!/usr/bin/env bash
# H07. Search recent files in an isolated XBEL profile.
set -euo pipefail
umask 077
app=$(realpath "$1")
base=$(realpath -m "$2")
mkdir "$base"
mkdir "$base"/{home,run,cache,config,data,state,storage}
chmod 1777 "$base/storage"
export TMPDIR="$base/run"
python3 -B scripts/view_profile.py "$base/config"
probe=qa/experience/recent-path.cpp
options=()
python3 -B - "$base" <<'XBEL'
from pathlib import Path
from sys import argv
from xml.etree import ElementTree as ET

base = Path(argv[1])
root = ET.Element("xbel")
for folder in ("Дом", "Работа"):
    path = Path(folder, "report.txt")
    target = base / "home" / path
    target.parent.mkdir()
    target.write_text(folder)
    ET.SubElement(root, "bookmark", href=(Path("/work/home") / path).as_uri())
ET.SubElement(root, "bookmark", href="file:///work/home/missing.txt")
ET.SubElement(root, "bookmark", href="sftp://hidden@example.invalid/secret/report.txt")
ET.ElementTree(root).write(base / "data/recently-used.xbel", encoding="utf-8")
XBEL
g++ -shared -fPIC -o "$base/probe.so" "$probe" $(pkg-config --cflags --libs Qt6Quick Qt6Test)
timeout 90 bwrap --die-with-parent --unshare-all --new-session --ro-bind /usr /usr --ro-bind-try /var/cache/fontconfig /var/cache/fontconfig \
    --symlink usr/lib /lib --symlink usr/lib /lib64 --ro-bind /etc /etc --proc /proc --dev /dev \
    --ro-bind "$app" /app --ro-bind "$(dirname "$app")/hics-fm-preview" /hics-fm-preview \
    --ro-bind "$base/probe.so" /probe.so --bind "$base" /work --bind "$base/home" /work/alias \
    --bind "$base/storage" /var/tmp --bind "$base/storage" /tmp --chdir /work/home \
    /usr/bin/env -i HOME=/work/home XDG_STATE_HOME=/work/state \
    XDG_CACHE_HOME=/work/cache XDG_CONFIG_HOME=/work/config XDG_DATA_HOME=/work/data XDG_RUNTIME_DIR=/work/run TMPDIR=/work/run \
    PATH=/usr/bin LANG="${3:-en_US.UTF-8}" QT_QPA_PLATFORM=offscreen QT_QUICK_BACKEND=software LD_PRELOAD=/probe.so "${options[@]}" /app \
    >"$base/preview.log" 2>&1 || { tail -30 "$base/preview.log" >&2; exit 1; }
if grep -E 'hics-fm-qml:|Ambiguous shortcut' "$base/preview.log" >&2; then
    exit 1
fi
grep "^PASS recent path" "$base/preview.log"
