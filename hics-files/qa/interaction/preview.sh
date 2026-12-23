#!/usr/bin/env bash
set -euo pipefail
binary=$(realpath "$1")
base=$(realpath -m "$2")
umask 077
mkdir "$base"
cpp=crates/hics-fm-qt/cpp
g++ -std=c++17 -fPIC -I "$cpp" qa/interaction/preview.cpp "$cpp/preview_texture.cpp" -o "$base/probe" $(pkg-config --cflags --libs Qt6Quick)
HOME="$base" QT_QPA_PLATFORM=offscreen XDG_RUNTIME_DIR="$base" timeout 15 "$base/probe"
HICS_FM_SMOKE_QUICKVIEW=1 HICS_FM_TEST_DELAYED_PREVIEW=1 python3 -B scripts/gui-smoke.py --binary "$binary" --output "$base/preview.png"
