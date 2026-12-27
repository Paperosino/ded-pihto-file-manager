#!/usr/bin/env bash
set -euo pipefail
binary=$(realpath "$1")
base=$(realpath -m "$2")
umask 077
mkdir "$base"
g++ -shared -fPIC -o "$base/probe.so" qa/archive-formats/probe.cpp $(pkg-config --cflags --libs Qt6Quick Qt6Test)
mkdir "$base"/{src,run,config,data}
python3 -B scripts/view_profile.py "$base/config"
fixtures=$(realpath crates/hics-fm-testkit/fixtures/archive)
cd "$base/src"
echo first > first.txt
echo second > second.txt
modes=(zip tar.gz tar.zst tar.bz2 tar.xz 7z rar4 rar5 solid)
if [[ ${3:-} == cab ]]; then modes=(cab); fi
if [[ ${3:-} == disabled ]]; then modes=(disabled); fi
for mode in "${modes[@]}"; do
    mkdir "$base/$mode"
    target="$base/$mode/test.$mode"
    case "$mode" in
        cab) gcab -c "$target" first.txt second.txt ;;
        solid)
            truncate -s 1073741824 a
            echo x > b
            target="$base/$mode/test.7z"
            7z a -ms=2g -mx=1 -mmt=1 -md=1m "$target" a b >/dev/null
            7z l -slt "$target" | grep -Fx 'Solid = +' >/dev/null ;;
        rar4|rar5|disabled)
            PYTHONPATH=$fixtures python3 -B -c 'from rar import rar4, rar5
import sys
from pathlib import Path
Path(sys.argv[1]).write_bytes((rar4 if sys.argv[2]=="rar4" else rar5)(b"first.txt",b"first"))' "$base/$mode/test.rar" "$mode" ;;
        zip|7z) 7z a "$target" first.txt second.txt >/dev/null ;;
        tar.bz2) tar cjf "$target" first.txt second.txt ;;
        tar.xz) tar cJf "$target" first.txt second.txt ;;
        tar.gz) tar czf "$target" first.txt second.txt ;;
        tar.zst)
            head -c 75497472 /dev/urandom >second.txt
            tar --zstd -cf "$target" first.txt second.txt
            test "$(stat -c %s "$target")" -gt 67108864
            echo second >second.txt ;;
    esac
    cd "$base/$mode"
    timeout 25 env -i MODE="$mode" HOME="$PWD" XDG_CONFIG_HOME="$base/config" XDG_DATA_HOME="$base/data" XDG_RUNTIME_DIR="$base/run" TMPDIR="$base/run" PATH=/usr/bin LANG=ru_RU.UTF-8 QT_QPA_PLATFORM=offscreen QT_QUICK_BACKEND=software LD_PRELOAD="$base/probe.so" "$binary"
    test -s "$PWD/view.png"
    echo "PASS graphical archive $mode"
    cd "$base/src"
done
