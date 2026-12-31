#!/usr/bin/env bash
# Pass the relocated install prefix and a new workspace.
set -euo pipefail
src=$(realpath "$(dirname "$0")/..")
prefix=$(realpath -e "$1")
out=$(realpath -m "$2")
mkdir "$out"
cd "$out"
unset QML_IMPORT_PATH QML2_IMPORT_PATH DISPLAY WAYLAND_DISPLAY
export XDG_RUNTIME_DIR="$out/runtime" HOME="$out/home" QT_QPA_PLATFORM=offscreen QT_QUICK_BACKEND=software
mkdir -m 700 "$HOME" "$XDG_RUNTIME_DIR"
sdk=()
if [[ -n ${MOTION_QT_ROOT:-} ]]; then
    sdk=("-DQt6_ROOT=$MOTION_QT_ROOT")
    export LD_LIBRARY_PATH="$MOTION_QT_ROOT/lib"
fi
mkdir library
cp -r "$src"/{CMakeLists.txt,cmake,src,include,tokens-v1.json} library/
rc=0
for adapter in dpfm hics; do
    mkdir "$adapter"
    cp -r "$src/examples/adapters"/{CMakeLists.txt,main.cpp,"$adapter"} "$adapter/"
    for mode in package subdir; do
        build="$adapter-$mode"
        if [[ $mode == package ]]; then
            args=("-DCMAKE_PREFIX_PATH=$prefix")
            imports="$prefix/lib/qt6/qml"
        else
            args=("-DMOTION_SOURCE=$out/library")
            imports="$out/$build/motion/lib/qt6/qml"
        fi
        (
            set -e
            cmake -S "$adapter" -B "$build" -G Ninja -DADAPTER="$adapter" -DCMAKE_BUILD_TYPE=Release "${sdk[@]}" "${args[@]}"
            cmake --build "$build" --target adapter -j2
            "${QT_BIN_DIR:-/usr/lib/qt6/bin}/qmllint" -I "$imports" --max-warnings 0 "$build"/{Presentation,Main}.qml
            timeout 10 "$build/adapter" --smoke
            echo "PASS $build"
        ) >"$build.log" 2>&1 &
        wait "$!" || rc=1
        tail -6 "$build.log"
    done
done
exit "$rc"
