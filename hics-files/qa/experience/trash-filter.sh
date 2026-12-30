#!/usr/bin/env bash
# H09. Disposable trash roots on two mounts.
set -euo pipefail
umask 077
app=$(realpath "$1")
base=$(realpath -m "$2")
mkdir "$base"
mkdir "$base"/{home,run,cache,config,data,state,storage}
chmod 1777 "$base/storage"
export TMPDIR="$base/run"
python3 -B scripts/view_profile.py "$base/config"
probe=qa/experience/trash-filter.cpp
options=()
other=$(mktemp -d /var/tmp/dpfm/h09.XXXXXXXX)
trap 'rm -rf -- "$other"' EXIT
[[ $(stat -c %d "$base") != $(stat -c %d "$other") ]] || { echo "Use a second filesystem for OUT" >&2; exit 1; }
uid=$(id -u)
for drive in "$base/diskA" "$other"; do
    folder=Home
    stamp=2024-02-29T13:22:05
    if [[ $drive == "$other" ]]; then folder=Projects; stamp=2026-03-15T12:23:34; fi
    root="$drive/.Trash-$uid"
    mkdir -p "$drive/$folder" "$root"/{files,info}
    printf %s "$folder" >"$root/files/report.txt"
    printf '[Trash Info]\nPath=%s/report.txt\nDeletionDate=%s\n' "$folder" "$stamp" >"$root/info/report.txt.trashinfo"
done
mkdir -p "$base/data/Trash"/{files,info}
printf unknown > "$base/data/Trash/files/unknown"
printf '[Trash Info]\nPath=/work/home/unknown\n' >"$base/data/Trash/info/unknown.trashinfo"
g++ -shared -fPIC -o "$base/probe.so" "$probe" $(pkg-config --cflags --libs Qt6Quick Qt6Test)
locale=en_US.UTF-8
if [[ ${3:-en} == ru ]]; then locale=ru_RU.UTF-8; fi
timeout 90 bwrap --die-with-parent --unshare-all --new-session --ro-bind /usr /usr --ro-bind-try /var/cache/fontconfig /var/cache/fontconfig \
    --symlink usr/lib /lib --symlink usr/lib /lib64 --ro-bind /etc /etc --proc /proc --dev /dev \
    --ro-bind "$app" /app --ro-bind "$(dirname "$app")/hics-fm-preview" /hics-fm-preview \
    --ro-bind "$base/probe.so" /probe.so --bind "$base" /work --bind "$base/diskA" /diskA --bind "$other" /diskB \
    --bind "$base/storage" /var/tmp --bind "$base/storage" /tmp --chdir /work/home \
    /usr/bin/env -i HOME=/work/home XDG_STATE_HOME=/work/state \
    XDG_CACHE_HOME=/work/cache XDG_CONFIG_HOME=/work/config XDG_DATA_HOME=/work/data XDG_RUNTIME_DIR=/work/run TMPDIR=/work/run \
    QT_FORCE_STDERR_LOGGING=1 HICS_FM_UI_LANGUAGE="${3:-en}" PATH=/usr/bin LANG="$locale" QT_QPA_PLATFORM=offscreen QT_QUICK_BACKEND=software LD_PRELOAD=/probe.so "${options[@]}" /app \
    >"$base/preview.log" 2>&1 || { tail -30 "$base/preview.log" >&2; exit 1; }
if grep -E 'hics-fm-qml:|Ambiguous shortcut' "$base/preview.log" >&2; then
    exit 1
fi
grep "^PASS trash filter" "$base/preview.log"
[[ $(cat "$other/Projects/report.txt") == Projects && ! -e "$other/.Trash-$uid/files/report.txt" && ! -e "$other/.Trash-$uid/info/report.txt.trashinfo" ]]
[[ $(cat "$base/diskA/.Trash-$uid/files/report.txt") == Home && -f "$base/diskA/.Trash-$uid/info/report.txt.trashinfo" && ! -e "$base/diskA/Home/report.txt" ]]
[[ $(cat "$base/data/Trash/files/unknown") == unknown ]]
