#!/usr/bin/env bash
set -euo pipefail
binary=$(realpath "$1")
d=$(realpath -m "$2")
umask 077
mkdir "$d"
mkdir "$d"/{home,run,config,data,state,storage}
chmod 1777 "$d/storage"
g++ -shared -fPIC -o "$d/probe.so" qa/archive-extract/probe.cpp $(pkg-config --cflags --libs Qt6Quick Qt6Test)
python3 - "$d/home/bundle.zip" <<'PY'
import sys
import zipfile
with zipfile.ZipFile(sys.argv[1],"w") as archive:
    archive.writestr("first",b"prefix")
    archive.writestr("last",b"suffix")
PY
timeout 45 bwrap --die-with-parent --unshare-all --new-session --ro-bind /usr /usr \
    --symlink usr/lib /lib --symlink usr/lib /lib64 --ro-bind /etc /etc --proc /proc --dev /dev \
    --ro-bind "$binary" /app --bind "$d" /work --bind "$d/storage" /var/tmp --chdir /work/home \
    /usr/bin/env -i HOME=/work/home CASE=temporary D=/work XDG_STATE_HOME=/work/state \
    XDG_CONFIG_HOME=/work/config XDG_DATA_HOME=/work/data XDG_RUNTIME_DIR=/work/run TMPDIR=/work/run \
    PATH=/usr/bin LANG=ru_RU.UTF-8 QT_QPA_PLATFORM=offscreen QT_QUICK_BACKEND=software LD_PRELOAD=/work/probe.so /app
test ! -e "$d/home/bundle"
dirs=("$d"/storage/hics-extract-*)
test "${#dirs[@]}" = 1
test "$(stat -c %a "${dirs[0]}")" = 700
test "$(cat "${dirs[0]}/first")" = prefix
test "$(cat "${dirs[0]}/last")" = suffix
for frame in menu ready opened; do test -s "$d/$frame.png"; done
echo "PASS no FUSE temporary extraction and navigation"
