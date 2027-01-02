#!/usr/bin/env bash
set -euo pipefail
binary=$(realpath "$1")
base=$(realpath -m "$2")
umask 077
mkdir "$base"
g++ -shared -fPIC -o "$base/probe.so" qa/archive-recovery/probe.cpp $(pkg-config --cflags --libs Qt6Quick Qt6Test)
mkdir "$base"/{home,run,config,data}
python3 -B scripts/view_profile.py "$base/config"
cd "$base/home"
python3 - <<'PY'
import zipfile,pathlib
with zipfile.ZipFile("whole.zip","w") as archive:
    for i in range(10):
        archive.writestr(f"item{i}",b"a"*8192)
b=pathlib.Path("whole.zip").read_bytes()
pathlib.Path("cut.zip").write_bytes(b[:len(b)*7//10])
with zipfile.ZipFile("legacy.zip","w") as archive:
    archive.writestr("x.txt",b"data")
p=pathlib.Path("legacy.zip")
p.write_bytes(p.read_bytes().replace(b"x.txt",b"\xe0.txt"))
PY
for mode in choose restart changed; do
if [[ $mode == changed ]];then touch -t 200601010101 legacy.zip;fi
timeout 30 env -i MODE="$mode" HOME="$PWD" D="$PWD" XDG_CONFIG_HOME="$base/config" XDG_DATA_HOME="$base/data" XDG_RUNTIME_DIR="$base/run" TMPDIR="$base/run" PATH=/usr/bin LANG=ru_RU.UTF-8 QT_QPA_PLATFORM=offscreen QT_QUICK_BACKEND=software LD_PRELOAD="$base/probe.so" "$binary"
done
for frame in choose restart changed; do test -s "$base/$frame.png";done
test -s "$base/cut.png"
test -s "$base/whole.png"
echo "PASS archive recovered warning and healthy reset"
