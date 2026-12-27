#!/usr/bin/env bash
set -euo pipefail
binary=$(realpath "$1")
base=$(realpath -m "$2")
umask 077
mkdir "$base"
g++ -shared -fPIC -o "$base/probe.so" qa/archive-create/probe.cpp $(pkg-config --cflags --libs Qt6Quick Qt6Test)
for mode in normal conflict replace; do
    d="$base/$mode"
    mkdir -p "$d"/{home,run,config,data}
    python3 -B scripts/view_profile.py "$d/config"
    (
        cd "$d/home"
        printf exact >a.txt
        timeout 20 env -i HOME="$PWD" CASE="$mode" D="$d" XDG_CONFIG_HOME="$d/config" XDG_DATA_HOME="$d/data" XDG_RUNTIME_DIR="$d/run" TMPDIR="$d/run" PATH=/usr/bin LANG=ru_RU.UTF-8 QT_QPA_PLATFORM=offscreen QT_QUICK_BACKEND=software LD_PRELOAD="$base/probe.so" "$binary"
        test -s "$d/dialog.png"
        test ! -e a.txt.tar.part
        case "$mode" in
            normal) python3 - <<'PY'
import tarfile
with tarfile.open("a.txt.tar","r:") as archive:
    assert archive.getnames()==["a.txt"], archive.getnames()
    assert archive.extractfile("a.txt").read()==b"exact", "wrong TAR bytes"
PY
            ;;
            conflict) test "$(cat a.txt.tar)" = keep ;;
            replace) test ! -e a.txt.tar && test "$(cat a.txt)" = replacement || exit 1 ;;
        esac
    )
    echo "PASS graphical TAR $mode"
done
