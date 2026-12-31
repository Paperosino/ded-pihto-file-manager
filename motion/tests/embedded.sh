#!/usr/bin/env bash
# No plugin search directory, no separately installed Motion shared library.
set -euo pipefail
cd "$(dirname "$0")/.."
out=$(realpath -m "${1:?build directory}")
prefix=${2:-/usr}
cmake -S . -B "$out" -G Ninja -DCMAKE_BUILD_TYPE=Release -DQt6_ROOT="$prefix" \
    -DHICS_MOTION_EMBEDDED=ON -DHICS_MOTION_TESTS=OFF -DHICS_MOTION_LAB=OFF
cmake --build "$out" --target MotionEmbedded -j2
export PKG_CONFIG_PATH="$prefix/lib/pkgconfig" LD_LIBRARY_PATH="$prefix/lib"
unset QML_IMPORT_PATH QML2_IMPORT_PATH
export QT_QPA_PLATFORM=offscreen QT_QUICK_BACKEND=software QT_FORCE_STDERR_LOGGING=1
# Exercise both the native registration and the bundled QML files.
read -ra qt <<<"$(pkg-config --define-variable=prefix="$prefix" --cflags --libs Qt6Quick Qt6Test)"
for test in popup transfer; do
    c++ -std=c++20 -fPIC "tests/$test.cpp" -Wl,--whole-archive "$out/libMotionEmbedded.a" \
        -Wl,--no-whole-archive "${qt[@]}" -o "$out/check-$test"
    timeout 15 "$out/check-$test" "$out/no-imports"
done
