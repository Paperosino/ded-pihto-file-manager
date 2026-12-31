#!/usr/bin/env bash
# Linux. SDK roots for 6.9, 6.12, an older Qt base, and a fresh work directory.
set -euo pipefail
here=$(realpath "$(dirname "$0")")
work=$(realpath -m "$4")
mkdir "$work"
check() {
    local root minor tools output
    root=$(realpath -e "$1")
    minor=$2
    output=$work/$minor
    tools=$root/bin
    if [[ -x "$root/lib/qt6/bin/qmllint" ]]; then tools=$root/lib/qt6/bin; fi
    "$tools/qmllint" --version 2>&1 | grep -F "qmllint $minor."
    MOTION_QT_ROOT="$root" QT_BIN_DIR="$tools" bash "$here/install.sh" "$output"
    for build in inactive client; do
        grep -Fx "Qt6_DIR:PATH=$root/lib/cmake/Qt6" "$output/$build/CMakeCache.txt"
        # Qt 6.9 adds private search paths itself in qt_add_qml_module.
        # Inspect actual compiler dependencies, not directories available to CMake.
        ninja -C "$output/$build" -t deps >"$output/$build.headers"
        grep -q '/QtCore/' "$output/$build.headers"
        if grep -E '/Qt[^ /]*/(.*/)?private/|/Qt[^ /]*/.*_p[0-9]*\.h$' "$output/$build.headers"; then
            echo "private Qt header" >&2
            exit 1
        fi
    done
    for target in client/{consumer,plugin_consumer} relocated/bin/MotionLab \
            relocated/lib/libMotionQuick.so relocated/lib/qt6/qml/Hics/Motion/libMotionQuickplugin.so; do
        readelf --dyn-syms -W "$output/$target" >"$output/$(basename "$target").symbols"
        if grep -E '@Qt_[^ ]*PRIVATE_API' "$output/$(basename "$target").symbols"; then
            echo "private Qt ABI in $target" >&2
            exit 1
        fi
    done
    for target in client/plugin_consumer relocated/bin/MotionLab relocated/lib/libMotionQuick.so; do
        LD_LIBRARY_PATH="$root/lib" ldd "$output/$target" >"$output/$(basename "$target").ldd"
        awk -v prefix="$root/lib/" '
            /not found/ {bad=1}
            /libQt6/ {if (index($3,prefix)!=1) bad=1; found++}
            END {exit bad || !found}
        ' "$output/$(basename "$target").ldd"
    done
    echo "PASS SDK $minor"
}
rc=0
for spec in 6.9 6.12; do
    sdk_root=$1
    if [[ $spec == 6.12 ]]; then sdk_root=$2; fi
    (set -e; check "$sdk_root" "$spec") >"$work/$spec.log" 2>&1 &
    pid=$!
    wait "$pid" || rc=1
    tail -8 "$work/$spec.log"
done
if cmake -S "$here/.." -B "$work/unsupported" -G Ninja -DQt6_ROOT="$(realpath -e "$3")" >"$work/unsupported.log" 2>&1; then
    echo "unsupported SDK accepted" >&2
    exit 1
fi
grep -E 'HICS Motion requires Qt >= 6[.]9[.] +Found Qt 6[.]' "$work/unsupported.log"
exit "$rc"
