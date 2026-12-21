#!/usr/bin/env bash
# Cargo shares the top-level executable path across feature selections.
set -euo pipefail
binary=$(realpath "$1")
base=$(realpath -m "$2")
args=(--locked --offline -p hics-fm-app)
off=(--no-default-features --features native-sftp,gvfs)
before=$(sha256sum "$binary")
restore() {
    cargo build "${args[@]}" -p hics-fm-cli
    [[ $(sha256sum "$binary") == "$before" ]]
}
cargo tree "${args[@]}" "${off[@]}" -e normal > "$base-disabled.txt"
! grep -Eq 'rar-reader v|unrar v' "$base-disabled.txt" || exit 21
cargo tree "${args[@]}" -e normal > "$base-enabled.txt"
grep -Fq 'rar-reader v' "$base-enabled.txt"
if grep -Eq 'unrar(-sys)? v|libarchive(-sys)? v' "$base-enabled.txt"; then exit 22; fi
trap restore EXIT
cargo build "${args[@]}" "${off[@]}"
bash qa/archive-formats/run.sh "$binary" "$base" disabled
trap - EXIT
restore
echo "PASS archive feature graph and restored application"
