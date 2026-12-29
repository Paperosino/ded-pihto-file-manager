#!/usr/bin/env bash
# REQ-UX-003. Enter a ZIP, cancel the pending listing and open it again.
set -euo pipefail
umask 077
app=$(realpath -e "$1")
out=$(realpath -m "$2")
case "$(findmnt -no FSTYPE -T "$(dirname "$out")")" in tmpfs|ramfs|"") exit 1 ;; esac
cd "$(dirname "$0")/../.."
mkdir "$out"
export TMPDIR="$out"
g++ -std=c++20 -shared -fPIC -Wall -Wextra -Werror qa/archive-open/probe.cpp \
    -o "$out/probe.so" $(pkg-config --cflags --libs Qt6Quick Qt6Test) -ldl
d="$out/escape"
mkdir -p "$d"/{home,run,config,data,cache,state,storage}
chmod 1777 "$d/storage"
python3 -B scripts/view_profile.py "$d/config"
python3 -B -c 'import sys,zipfile; zipfile.ZipFile(sys.argv[1],"x").writestr("inside.txt", b"fixture")' "$d/home/bundle.zip"
sha256sum "$d/home/bundle.zip" >"$d/before"
timeout -k 3 45 bwrap --die-with-parent --unshare-all --new-session --cap-drop ALL \
    --ro-bind /usr /usr --ro-bind-try /var/cache/fontconfig /var/cache/fontconfig \
    --symlink usr/lib /lib --symlink usr/lib /lib64 --ro-bind /etc /etc --proc /proc --dev /dev \
    --ro-bind "$app" /app --ro-bind "$out/probe.so" /probe.so --bind "$d" /work \
    --bind "$d/storage" /var/tmp --bind "$d/storage" /tmp --chdir /work/home \
    /usr/bin/env -i HOME=/work/home XDG_STATE_HOME=/work/state XDG_CACHE_HOME=/work/cache \
    XDG_CONFIG_HOME=/work/config XDG_DATA_HOME=/work/data XDG_RUNTIME_DIR=/work/run TMPDIR=/work/run \
    QT_SCALE_FACTOR=1 QT_FORCE_STDERR_LOGGING=1 PATH=/usr/bin LANG=en_US.UTF-8 QT_QPA_PLATFORM=offscreen \
    QT_QUICK_BACKEND=software LD_PRELOAD=/probe.so /app >"$d/probe.log" 2>&1 || {
        tail -30 "$d/probe.log" >&2
        exit 1
    }
if grep -E 'hics-fm-qml:|Ambiguous shortcut' "$d/probe.log" >&2; then exit 1; fi
sha256sum --quiet -c "$d/before"
test -s "$d/loading.png"
grep -E '^(UX003 |PASS archive open )' "$d/probe.log"
