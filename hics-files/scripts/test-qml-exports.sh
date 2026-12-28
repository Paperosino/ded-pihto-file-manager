#!/usr/bin/env bash
# Inspect precisely the OUT_DIR used by this build, even with multiple Cargo profiles.
set -euo pipefail
export LC_ALL=C.UTF-8
cd "$(dirname "$0")/.."
build=$(mktemp -d "${TMPDIR:?set TMPDIR to disk storage}/qml-export.XXXXXXXX")
trap 'python3 -B -c "import shutil,sys; shutil.rmtree(sys.argv[1])" "$build"' EXIT
cmake -S . -B "$build"
# Keep the acceptance build's feature graph. --workspace can relink the
# GUI with different features between fingerprinting and visual capture.
cargo build --locked --offline -p hics-fm-app -p hics-fm-cli --message-format=json-render-diagnostics |
    python3 -B scripts/check-qml-type-inventory.py --strict --self-test --cargo-json \
        --destination "$build/qml-tooling"
ctest --test-dir "$build" --no-tests=error -V -R '^qml-tooling-install$'
# A previous successful install must not conceal a missing native descriptor.
mv "$build/qml-tooling/Hics/Native/plugin.qmltypes" "$build/withheld"
if ctest --test-dir "$build" --no-tests=error -V -R '^qml-tooling-install$' >"$build/negative.log" 2>&1; then
    echo "Missing native typeinfo was accepted" >&2
    exit 1
fi
grep -F 'Hics/Native/plugin.qmltypes' "$build/negative.log" | grep -F 'No such file or directory'
echo 'PASS QML install rejects missing native typeinfo'
