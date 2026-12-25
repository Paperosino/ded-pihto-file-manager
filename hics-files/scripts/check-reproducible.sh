#!/usr/bin/env bash
# REQ-UX-022: two independent remapped builds must produce identical artifacts.
set -euo pipefail
cd "$(dirname "$0")/.."
base=$(mktemp -d "${TMPDIR:-/var/tmp}/hics-repro.XXXXXX")
trap 'rm -rf -- "$base"' EXIT
for side in a b; do
  target="$base/$side"
  flags="--remap-path-prefix=$base/a=/repro --remap-path-prefix=$base/b=/repro"
  RUSTFLAGS="$flags" CARGO_BUILD_JOBS=1 CARGO_TARGET_DIR="$target" \
    cargo build --offline --locked -p hics-fm-core --release >"$base/$side.log" 2>&1
done
a=$(sha256sum "$base/a/release/libhics_fm_core.rlib" | cut -d' ' -f1)
b=$(sha256sum "$base/b/release/libhics_fm_core.rlib" | cut -d' ' -f1)
[[ "$a" == "$b" ]] || { echo "reproducible: mismatch $a $b" >&2; exit 1; }
echo "PASS reproducible core rlib=$a"
