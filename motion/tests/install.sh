#!/usr/bin/env bash
# Run with a fresh disk-backed directory and the coordinator's QA lock.
set -euo pipefail
source_dir=$(realpath "$(dirname "$0")/..")
work=$(realpath -m "$1")
mkdir "$work"
cd "$work"
unset DISPLAY WAYLAND_DISPLAY QML_IMPORT_PATH QML2_IMPORT_PATH LD_LIBRARY_PATH
sdk=()
if [[ -n ${MOTION_QT_ROOT:-} ]]; then
    root=$(realpath -e "$MOTION_QT_ROOT")
    sdk=("-DQt6_ROOT=$root")
    export LD_LIBRARY_PATH="$root/lib"
fi
export QT_FORCE_STDERR_LOGGING=1 QT_QPA_PLATFORM=offscreen QT_QUICK_BACKEND=software
export XDG_RUNTIME_DIR="$work/runtime" HOME="$work/home"
mkdir -m 700 "$XDG_RUNTIME_DIR" "$HOME"
cp -r "$source_dir/examples/consumer" sample
cmake -S "$source_dir" "${sdk[@]}" -B build -G Ninja -DCMAKE_BUILD_TYPE=Release \
    -DCMAKE_INSTALL_PREFIX="$work/original"
cmake --build build -j2
ctest --test-dir build --output-on-failure
cmake --install build
mv original relocated
mv build inactive
if grep -RF -e "$source_dir" -e "$work/original" -e "$work/build" --include='*.cmake' \
        --include='*.qmltypes' --include=qmldir relocated; then
    echo "package contains non-relocatable references" >&2
    exit 1
fi
cmake -S sample "${sdk[@]}" -B client -G Ninja -DCMAKE_PREFIX_PATH="$work/relocated"
cmake --build client -j2
imports=$(cat client/import-path)
test -s "$imports/Hics/Motion/MotionQuick.qmltypes"
grep -q 'Hics.Motion/MotionScalar 1.0' "$imports/Hics/Motion/MotionQuick.qmltypes"
"${QT_BIN_DIR:-/usr/lib/qt6/bin}/qmllint" -I "$imports" --max-warnings 0 sample/Probe.qml
"${QT_BIN_DIR:-/usr/lib/qt6/bin}/qmllint" -I "$imports" --max-warnings 0 "$imports/Hics/Motion/MotionPriority.qml"
timeout 10 client/consumer
timeout 10 client/plugin_consumer
timeout 10 relocated/bin/MotionLab --smoke
# Negative control in the disposable prefix only. Restore even on assertion failure.
mv "$imports/Hics/Motion" hidden-module
trap 'mv hidden-module "$imports/Hics/Motion"' EXIT
status=0
LC_ALL=C.UTF-8 timeout 10 client/plugin_consumer >negative.log 2>&1 || status=$?
test "$status" = 2
grep -F 'module "Hics.Motion" is not installed' negative.log
mv hidden-module "$imports/Hics/Motion"
trap - EXIT
timeout 10 client/plugin_consumer
echo 'PASS relocated package, types, lint, consumer and MotionLab'
# Build the original consumer against the relocated package, never the source tree.
for baseline in "$source_dir"/tests/api/*; do
    version=$(basename "$baseline")
    (cd "$baseline"; sha256sum -c SHA256SUMS)
    cp -r "$baseline" "example-$version"
    cmake -S "example-$version" "${sdk[@]}" -B "contract-$version" -G Ninja \
        -DCMAKE_PREFIX_PATH="$work/relocated"
    cmake --build "contract-$version" -j2
    "${QT_BIN_DIR:-/usr/lib/qt6/bin}/qmllint" -I "$imports" --max-warnings 0 "example-$version/Contract.qml"
    timeout 10 "contract-$version/contract"
done
# The frozen consumer must reject an incompatible token file.
tokens="$work/relocated/share/HicsMotion/tokens-v1.json"
mv "$tokens" "$work/saved-tokens"
trap 'mv "$work/saved-tokens" "$tokens"' EXIT
sed 's/"schema": 1/"schema": 2/' "$work/saved-tokens" >"$tokens"
status=0
timeout 10 contract-1.0/contract || status=$?
test "$status" = 2
mv "$work/saved-tokens" "$tokens"
trap - EXIT
timeout 10 contract-1.0/contract
echo 'PASS incompatible token schema rejected and original restored'
