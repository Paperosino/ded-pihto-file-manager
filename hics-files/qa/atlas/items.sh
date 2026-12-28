#!/usr/bin/env bash
set -euo pipefail
umask 077
cd "$(dirname "$0")/../.."
base=$(realpath -e "${1:?directory from run.sh}")
test -s "$base/count.so"
case "$(findmnt -no FSTYPE -T "$base")" in tmpfs|ramfs|"") exit 1 ;; esac
export TMPDIR="$base" XDG_CACHE_HOME="$base/cache"
cpp=crates/hics-fm-qt/cpp
qtgui=$(pkg-config --variable=includedir Qt6Gui)/QtGui/$(pkg-config --modversion Qt6Gui)/QtGui
read -ra qtflags <<<"$(pkg-config --cflags --libs Qt6Quick)"
/usr/lib/qt6/moc "$cpp/thumbnail_item.h" -o "$base/moc_item.cpp"
g++ -std=c++17 -Wall -Wextra -Werror -fPIC -I"$qtgui" -I"$cpp" qa/atlas/items.cpp \
    "$cpp/thumbnail_item.cpp" "$cpp/preview_texture.cpp" "$base/moc_item.cpp" \
    -o "$base/items" "${qtflags[@]}" -ldl
export QT_QUICK_BACKEND=rhi QT_QPA_PLATFORM=offscreen QSG_RENDERER_DEBUG=render QSG_RENDER_LOOP=basic
export QSG_RHI_BACKEND=opengl LIBGL_ALWAYS_SOFTWARE=1 QT_FORCE_STDERR_LOGGING=1
ulimit -c 0
for scale in 1 1.5 2; do
    timeout -k 2 30 env QT_SCALE_FACTOR="$scale" LD_PRELOAD="$base/count.so" "$base/items" \
        2>&1 | tee "$base/items-$scale.log"
    echo "PASS atlas slots and pixels scale=$scale"
done
