#!/usr/bin/env bash
set -euo pipefail
umask 077
app=$(realpath -e "$1")
d=$(realpath -m "$2")
mkdir "$d"
mkdir "$d"/{home,run,config,data,cache,state,storage}
python3 -B scripts/view_profile.py "$d/config"
TMPDIR="$d/run" g++ -std=c++20 -shared -fPIC -o "$d/probe.so" -DHICS_VISIT_TEST qa/keyboard/history.cpp $(pkg-config --cflags --libs Qt6Quick Qt6Test)
mkdir -p "$d/home/a/b"
touch "$d/home/a/b/leaf"
options=()
if [[ ${3:-} == columns ]]; then options+=(HICS_TEST_COLUMNS=1); fi
for phase in visit restart; do
if [[ $phase == restart ]]; then options+=(CHECK_RESTART=1); fi
timeout 75 bwrap --die-with-parent --unshare-all --new-session --cap-drop ALL \
    --ro-bind /usr /usr --ro-bind-try /var/cache/fontconfig /var/cache/fontconfig \
    --symlink usr/lib /lib --symlink usr/lib /lib64 --ro-bind /etc /etc --proc /proc --dev /dev \
    --ro-bind "$app" /app --ro-bind "$d/probe.so" /probe.so --bind "$d" /work \
    --bind "$d/storage" /var/tmp --bind "$d/storage" /tmp --chdir /work/home \
    /usr/bin/env -i HOME=/work/home XDG_STATE_HOME=/work/state XDG_CACHE_HOME=/work/cache \
    XDG_CONFIG_HOME=/work/config XDG_DATA_HOME=/work/data XDG_RUNTIME_DIR=/work/run \
    TMPDIR=/work/run PATH=/usr/bin LANG=en_US.UTF-8 QT_QPA_PLATFORM=offscreen \
    HICS_FM_DISABLE_IO_URING=1 QT_QUICK_BACKEND=software LD_PRELOAD=/probe.so "${options[@]}" /app 9>&- >"$d/$phase.log" 2>&1 || { echo "exit $?"; tail -14 "$d/$phase.log"; exit 1; }
grep '^PASS ' "$d/$phase.log"
if grep -E 'hics-fm-qml:|Binding loop|TypeError:|ReferenceError:' "$d/$phase.log"; then exit 1; fi
done
grep -Fx 'PASS visit filter seek forget clear new branch' "$d/visit.log"
grep -Fx 'PASS no previous visits after restart' "$d/restart.log"
