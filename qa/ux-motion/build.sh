#!/usr/bin/env bash
set -euo pipefail
out=$(realpath "$1")
xml=/usr/share/wayland-protocols/stable/presentation-time/presentation-time.xml
wayland-scanner client-header "$xml" "$out/presentation.h"
wayland-scanner private-code "$xml" "$out/presentation.c"
cc -fPIC -c "$out/presentation.c" -o "$out/presentation.o"
inc=$(pkg-config --variable=includedir Qt6Gui)
version=$(pkg-config --modversion Qt6Gui)
g++ -O2 -shared -fPIC -I"$out" -I"$inc/QtGui/$version" -I"$inc/QtCore/$version" -I"$inc/QtCore/$version/QtCore" \
    qa/ux-motion/frames.cpp "$out/presentation.o" -o "$out/frames.so" $(pkg-config --cflags --libs Qt6Quick wayland-client)
