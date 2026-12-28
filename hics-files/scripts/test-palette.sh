#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")/.."
task_build=$(mktemp -d)
trap 'rm -rf "$task_build"' EXIT
"$(pkg-config --variable=libexecdir Qt6Core)/moc" crates/hics-fm-qt/cpp/palette.h -o "$task_build/moc_palette.cpp"
c++ -std=c++23 -fPIC -Icrates/hics-fm-qt/cpp tests/palette.cpp \
    crates/hics-fm-qt/cpp/palette.cpp crates/hics-fm-hics/cpp/shell_palette.cpp "$task_build/moc_palette.cpp" \
    $(pkg-config --cflags --libs Qt6Core Qt6Gui Qt6Concurrent) -o "$task_build/test-palette"
"$task_build/test-palette"
"$task_build/test-palette" --missing
