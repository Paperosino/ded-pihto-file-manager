#!/usr/bin/env bash
set -euo pipefail
umask 077
scripts=$(realpath scripts)
app=$(realpath -e "$1")
d=$(realpath -m "$2")
mkdir "$d"
mkdir "$d"/{home,run,config,data,cache,a,b,state}
python3 -B scripts/view_profile.py "$d/config"
TMPDIR="$d/run" g++ -std=c++20 -shared -fPIC -o "$d/probe.so" qa/experience/collection.cpp $(pkg-config --cflags --libs Qt6Quick Qt6Test)
printf 'first' >"$d/a/report.txt"
printf 'second' >"$d/b/report.txt"
printf 'third' >"$d/a/single.txt"
cd "$d/home"
timeout 70 env -i HOME="$PWD" XDG_CONFIG_HOME="$d/config" XDG_CACHE_HOME="$d/cache" \
    XDG_DATA_HOME="$d/data" XDG_STATE_HOME="$d/state" XDG_RUNTIME_DIR="$d/run" TMPDIR="$d/run" PATH=/usr/bin LANG=ru_RU.UTF-8 \
    QT_QPA_PLATFORM=offscreen QT_QUICK_BACKEND=software LD_PRELOAD="$d/probe.so" D="$d" "$app" >"$d/probe.log" 2>&1 || { tail -18 "$d/probe.log"; exit 1; }
grep -F 'PASS collection drop references clipboard archive replacement copy' "$d/probe.log"
if grep -E 'hics-fm-qml:|Binding loop|TypeError:|ReferenceError:' "$d/probe.log"; then exit 1; fi
python3 -B - <<'PY'
from pathlib import Path
import tarfile
with tarfile.open("Collection.tar") as tar:
    assert [(item.name,tar.extractfile(item).read()) for item in tar] == [("0001/report.txt",b"first"),("0002/report.txt",b"second")]
assert Path("report.txt").read_bytes()==Path("../a/report.txt").read_bytes()==b"first"
assert Path("single.txt").read_bytes()==Path("../a/single.txt").read_bytes()==b"third"
assert Path("../b/report.txt.old").read_bytes()==b"second"
assert Path("../b/report.txt").read_bytes()==b"replacement"
PY
mkdir "$d"/{sendhome,sendconfig,sendstate}
python3 -B "$scripts/view_profile.py" "$d/sendconfig"
mv "$d/home" "$d/results"
mv "$d/sendhome" "$d/home"
cd "$d/home"
timeout 70 env -i SEND_TEST=1 HOME="$PWD" XDG_CONFIG_HOME="$d/sendconfig" XDG_CACHE_HOME="$d/cache" \
    XDG_DATA_HOME="$d/data" XDG_STATE_HOME="$d/sendstate" XDG_RUNTIME_DIR="$d/run" TMPDIR="$d/run" PATH=/usr/bin LANG=ru_RU.UTF-8 \
    QT_QPA_PLATFORM=offscreen QT_QUICK_BACKEND=software LD_PRELOAD="$d/probe.so" D="$d" "$app" >"$d/send.log" 2>&1 || { tail -18 "$d/send.log"; exit 1; }
grep -Fx 'PASS send collection to other pane' "$d/send.log"
cmp "$d/a/single.txt" "$d/home/single.txt"
