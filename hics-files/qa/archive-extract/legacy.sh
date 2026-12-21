#!/usr/bin/env bash
set -euo pipefail
binary=$(realpath "$1")
d=$(realpath -m "$2")
umask 077
mkdir "$d"
mkdir "$d"/{home,run,config,data,state,storage}
chmod 1777 "$d/storage"
g++ -shared -fPIC -o "$d/probe.so" qa/archive-extract/probe.cpp $(pkg-config --cflags --libs Qt6Quick Qt6Test)
printf 'archive payload' > "$d/item"
(cd "$d" && printf 'example\nexample\n' | 7z a -tzip -mem=ZipCrypto -p home/bundle.zip item >/dev/null)
timeout 45 bwrap --die-with-parent --unshare-all --new-session --ro-bind /usr /usr \
    --symlink usr/lib /lib --symlink usr/lib /lib64 --ro-bind /etc /etc --proc /proc --dev /dev \
    --ro-bind "$binary" /app --bind "$d" /work --bind "$d/storage" /var/tmp --chdir /work/home \
    /usr/bin/env -i HOME=/work/home CASE=legacy D=/work XDG_STATE_HOME=/work/state \
    XDG_CONFIG_HOME=/work/config XDG_DATA_HOME=/work/data XDG_RUNTIME_DIR=/work/run TMPDIR=/work/run \
    PATH=/usr/bin LANG=ru_RU.UTF-8 QT_QPA_PLATFORM=offscreen QT_QUICK_BACKEND=software LD_PRELOAD=/work/probe.so /app
cmp "$d/item" "$d/home/bundle/item"
test -s "$d/challenge.png"
test -s "$d/retry.png"
echo "PASS weak ZIP warning, unpublished retry, verified payload"
