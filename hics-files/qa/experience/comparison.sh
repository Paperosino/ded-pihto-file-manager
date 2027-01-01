#!/usr/bin/env bash
# B01 — Compare two trees mounted read-only in a packaged window.
set -euo pipefail
umask 077
app=$(realpath "$1")
base=$(realpath -m "$2")
mkdir "$base"
mkdir "$base"/{home,run,cache,config,data,state,storage}
chmod 1777 "$base/storage"
export TMPDIR="$base/run"
python3 -B scripts/view_profile.py "$base/config"
lang=ru_RU.UTF-8
if [[ ${3:-} == compare-rtl ]]; then lang=ar_EG.UTF-8; fi
if [[ ${3:-} == usage-scale || ${3:-} == duplicates-pages || ${3:-} == compare-scale ]]; then
    printf '\n[a11y]\nui_scale = 200\n' >>"$base/config/hics-fm/config.toml"
fi
probe=qa/experience/comparison.cpp
mkdir -p "$base"/{home,right}/nested
for side in home right; do
    path="$base/$side"
    ln -s .. "$path/nested/loop"
    printf secret >"$path/denied"
    touch "$path/time"
    truncate -s 64M "$path/sparse"
done
printf aaa >"$base/home/nested/test"
printf bbb >"$base/right/nested/test"
printf a >"$base/home/size"
printf ab >"$base/right/size"
touch "$base/home/left" "$base/right/right" "$base/home/kind"
mkdir "$base/right/kind"
touch -h -d @12345 "$base"/{home,right}/{nested/test,nested/loop,denied,time,sparse}
touch -d @12345.000000012 "$base/right/time"
chmod 000 "$base/right/denied"
trap 'chmod 600 "$base/right/denied"' EXIT
home_mount=(--ro-bind "$base/home" /work/home)
case ${3:-} in
    duplicates-new|duplicates-old|duplicates-stale|update-interrupted) home_mount=() ;;
esac
if [[ ${3:-} == duplicates* ]]; then
    cp "$base/home/nested/test" "$base/home/copy"
    touch -d @12345.000000013 "$base/home/copy"
    ln "$base/home/copy" "$base/home/link"
    printf xyz >"$base/home/different"
    ln "$base/home/size" "$base/home/only-alias"
fi
if [[ ${3:-} == duplicates-pages ]]; then
    for i in {001..103}; do printf aaa >"$base/home/member-$i"; done
fi
if [[ ${3:-} == duplicates-art ]]; then
    python3 - "$base/home" <<'IMAGE'
import pathlib, struct, sys, zlib
def chunk(kind, data):
    return struct.pack(">I", len(data)) + kind + data + struct.pack(">I", zlib.crc32(kind + data))
header = struct.pack(">IIBBBBB", 64, 64, 8, 2, 0, 0, 0)
pixels = (bytes([0]) + bytes([16, 215, 72]) * 64) * 64
png = bytes.fromhex("89504e470d0a1a0a") + chunk(b"IHDR", header) + chunk(b"IDAT", zlib.compress(pixels)) + chunk(b"IEND", b"")
for name in ("first", "nested/photo #1.PNG"):
    (pathlib.Path(sys.argv[1]) / name).write_bytes(png)
IMAGE
    touch -d @12345 "$base/home/first"
fi
if [[ ${3:-} == usage* ]]; then
    mv "$base/home" "$base/unused"
    mkdir -p "$base/home/"{closed,deep}
    truncate -s 64M "$base/home/deep/sparse"
    head -c 8192 /dev/urandom >"$base/home/real"
    ln "$base/home/real" "$base/home/deep/alias"
    if [[ ${3:-} == usage-charts || ${3:-} == usage-scale ]]; then
        for name in alpha beta; do
            head -c 4096 /dev/urandom >"$base/home/$name"
        done
    elif [[ ${3:-} == usage-pages ]]; then
        for n in {1..100}; do
            head -c 4096 /dev/urandom >"$base/home/part$n"
        done
    fi
    chmod 000 "$base/home/closed"
    trap 'chmod 600 "$base/right/denied"; chmod 700 "$base/home/closed"' EXIT
fi
if [[ ${3:-} == sha* ]]; then
    mv "$base/home" "$base/unused-home"
    mkdir "$base/home"
    printf abc >"$base/home/input"
    if [[ $3 == sha-many ]]; then
        touch "$base/home/empty"
    elif [[ $3 == sha-list ]]; then
        mv "$base/home/input" "$base/home/.input"
        mkdir "$base/home/.sub"
        printf changed >"$base/home/.sub/wrong"
        touch "$base/home/.closed"
        chmod 000 "$base/home/.closed"
        trap 'chmod 600 "$base/right/denied" "$base/home/.closed"' EXIT
        hash=$(sha256sum "$base/home/.input" | cut -d' ' -f1)
        for file in .input .sub/wrong .missing .closed; do
            printf '%s  %s\n' "$hash" "$file"
        done >"$base/home/sums"
    fi
fi
right_mode=--ro-bind
if [[ ${3:-} == update* ]]; then
    right_mode=--bind
    mv "$base/home" "$base/unused-home"
    mv "$base/right" "$base/unused-right"
    trap 'chmod 600 "$base/unused-right/denied"' EXIT
    mkdir -p "$base"/{home,right}/nested "$base/home/added"
    printf new >"$base/home/added/item"
    printf more >"$base/home/nested/child"
    printf updated >"$base/home/change"
    printf old >"$base/right/change"
    case "$3" in
        update-ten|update-interrupted)
            for n in {1..8}; do
                mkdir "$base"/{home,right}/z"$n"
                printf x > "$base/home/z$n/item"
            done ;;
        update-text)
            printf 'one\n<em>two</em>\nend' >"$base/home/change"
            printf 'one\nend' >"$base/right/change" ;;
        update-edits)
            printf 'title\nprice: 121 EUR\ncommon\n<img src="x">\nend' >"$base/home/change"
            printf 'title\nprice: 135 EUR\ncommon\nnew text\nend' >"$base/right/change" ;;
        update-binary)
            printf 'abc\0binary' >"$base/home/change"
            printf 'abc\0' >"$base/right/change" ;;
        update-image)
            python3 -B - "$base" <<'PNG'
from pathlib import Path
import zlib, struct, sys
def chunk(tag, data):
    return struct.pack(">I",len(data))+tag+data+struct.pack(">I",zlib.crc32(tag+data))
for folder, color, size in [('home',bytes([255,0,0]),32),('right',bytes([0,0,255]),80)]:
    header=struct.pack('>IIBBBBB',size,size,8,2,0,0,0)
    data=zlib.compress((b'\0'+color*size)*size)
    (Path(sys.argv[1])/folder/'change').write_bytes(b'\x89PNG\r\n\x1a\n'+chunk(b'IHDR',header)+chunk(b'IDAT',data)+chunk(b'IEND',b''))
PNG
            ;;
    esac
    printf ignored >"$base/home/skip"
    printf stay >"$base/right/skip"
    printf keep >"$base/right/untouched"
fi
if [[ ${3:-} == table* ]]; then
    right_mode=--bind
    mv "$base/home" "$base/unused-home"
    mv "$base/right" "$base/unused-right"
    trap 'chmod 600 "$base/unused-right/denied"' EXIT
    mkdir -p "$base"/{home,right}/group
    printf added >"$base/home/group/add"
    printf preserved >"$base/right/group/keep"
    for name in alpha.txt beta.txt; do
        printf new >"$base/home/$name"
        printf old >"$base/right/$name"
    done
    printf fresh >"$base/home/late"
fi
g++ -shared -fPIC -o "$base/probe.so" "$probe" $(pkg-config --cflags --libs Qt6Quick Qt6Test)
timeout 90 bwrap --die-with-parent --unshare-all --new-session --ro-bind /usr /usr --ro-bind-try /var/cache/fontconfig /var/cache/fontconfig \
    --symlink usr/lib /lib --symlink usr/lib /lib64 --ro-bind /etc /etc --proc /proc --dev /dev \
    --ro-bind "$app" /app --ro-bind "$(dirname "$app")/hics-fm-preview" /hics-fm-preview \
    --ro-bind "$base/probe.so" /probe.so --bind "$base" /work "${home_mount[@]}" "$right_mode" "$base/right" /work/right \
    --bind "$base/storage" /var/tmp --bind "$base/storage" /tmp --chdir /work/home \
    /usr/bin/env -i HOME=/work/home XDG_STATE_HOME=/work/state \
    XDG_CACHE_HOME=/work/cache XDG_CONFIG_HOME=/work/config XDG_DATA_HOME=/work/data XDG_RUNTIME_DIR=/work/run TMPDIR=/work/run \
    PATH=/usr/bin LANG="$lang" QT_QPA_PLATFORM=offscreen QT_QUICK_BACKEND=software LD_PRELOAD=/probe.so CHECK_MODE="${3:-compare}" /app \
    >"$base/preview.log" 2>&1 || { tail -30 "$base/preview.log" >&2; exit 1; }
if grep -E 'hics-fm-qml:|Ambiguous shortcut' "$base/preview.log" >&2; then
    exit 1
fi
grep "^PASS compare" "$base/preview.log"
