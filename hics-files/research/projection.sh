#!/usr/bin/env bash
# From hics-files, use a dedicated target on disk.
set -euo pipefail
d=$(mktemp -d "${TMPDIR:?}/projection.XXXXXXXX")
trap 'rm -rf "$d"' EXIT
CARGO_PROFILE_DEV_DEBUG=0 cargo build --offline --locked -j1 -p hics-fm-vfs --lib
deps=${CARGO_TARGET_DIR:?}/debug/deps
args=()
for lib in tokio tokio_util hics_fm_core hics_fm_vfs; do
    files=("$deps"/lib"$lib"-*.rlib)
    [[ ${#files[@]} == 1 ]]
    args+=(--extern "$lib=${files[0]}")
done
for ver in base current; do
    source_file() {
        local file=crates/hics-fm-qt/src/$1
        if [[ $ver == base ]]; then git show "ec8480eb:hics-files/$file"; else cat "$file"; fi
    }
    {
        echo "mod $ver { use super::*;"
        source_file model/ordering.rs | sed -n '/^type FilteredIndices/p; /^fn project_rows</,/^}/p; /^pub(super) fn filtered_indices(/,/^}/p'
        source_file row.rs | sed -n '/^pub(crate) async fn enrich_sort_metadata/,/^}/p'
        echo '}'
    } >> "$d/functions.rs"
done
cp research/projection.rs "$d/"
rustc --edition 2021 -O -L dependency="$deps" "${args[@]}" "$d/projection.rs" -o "$d/probe"
"$d/probe"
