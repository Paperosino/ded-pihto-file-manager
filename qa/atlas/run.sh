#!/usr/bin/env bash
# Build the QA-only preload and verify that the meter sees both sides of <=4.
set -euo pipefail
umask 077
cd "$(dirname "$0")/../.."
base=$(realpath -m "${1:?new disk directory}")
case "$base" in /tmp|/tmp/*|/dev/shm|/dev/shm/*) exit 1 ;; esac
case "$(findmnt -no FSTYPE -T "$(dirname "$base")")" in tmpfs|ramfs|"") exit 1 ;; esac
mkdir "$base"
export TMPDIR="$base" XDG_CACHE_HOME="$base/cache"
qtgui=$(pkg-config --variable=includedir Qt6Gui)/QtGui/$(pkg-config --modversion Qt6Gui)/QtGui
read -ra qtflags <<<"$(pkg-config --cflags --libs Qt6Quick)"
g++ -std=c++20 -Wall -Wextra -Werror -fPIC -shared -I"$qtgui" qa/atlas/count.cpp -o "$base/count.so" "${qtflags[@]}" -ldl
g++ -std=c++20 -Wall -Wextra -Werror -fPIC qa/atlas/scene.cpp -o "$base/scene" "${qtflags[@]}" -ldl
export QT_QUICK_BACKEND=rhi
export QT_QPA_PLATFORM=offscreen QSG_RENDERER_DEBUG=render QSG_RENDER_LOOP=basic
export QSG_RHI_BACKEND=opengl LIBGL_ALWAYS_SOFTWARE=1
run_scene() {
    timeout -k 2 15 env LD_PRELOAD="$base/count.so" "$base/scene" "$1" >"$base/$2.log" 2>&1
}
for groups in 1 4 5; do
    run_scene "$groups" "$groups" || { cat "$base/$groups.log"; exit 1; }
    awk -v expected="total=$groups" '/^ATLAS frame=/{if ($NF != expected) exit 1; n++} END{if(n<4)exit 1}' "$base/$groups.log"
done
grep -Eq '^ATLAS frame=[0-9]+ draw=1 indexed=4 total=5$' "$base/5.log"
for backend in software null; do
    if [[ $backend == software ]]; then
        export QT_QUICK_BACKEND=software
    else
        export QT_QUICK_BACKEND=rhi
        export QSG_RHI_BACKEND=null
    fi
    result=0
    run_scene 1 "$backend" || result=$?
    [[ $result == 77 ]] && grep -q '^ATLAS refused:' "$base/$backend.log" || { cat "$base/$backend.log"; exit 1; }
done
echo 'PASS atlas draw meter controls (1, 4, 5, software refused, null refused)'
