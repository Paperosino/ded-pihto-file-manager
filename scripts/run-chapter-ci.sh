#!/usr/bin/env bash
# Run only in a clean checkout. The caller serializes heavy work.
set -euo pipefail
: "${CARGO_TARGET_DIR:?}" "${HICS_CHAPTER_EXT4:?}" "${TMPDIR:?}"
test "$(findmnt -no FSTYPE -T "$HICS_CHAPTER_EXT4")" = ext4
test "$(findmnt -no FSTYPE -T "$TMPDIR")" = btrfs
python3 -B scripts/test-chapter-bench.py
python3 -B scripts/chapter_bench.py --coverage >/dev/null
cargo build --locked --offline -p dpfm-app --message-format=json-render-diagnostics |
    python3 -B scripts/check-qml-type-inventory.py --strict --cargo-json
cargo build --locked --offline -p dpfm-backend-local -p dpfm-vfs -p dpfm-ops -p dpfm-search \
    --example chapter_ops --example cache_latency --example chapter_index \
    --example attribute_pressure --example idle_acceptance
cargo build --locked --offline --release -p dpfm-testkit
cargo build --locked --offline --release -p dpfm-backend-local -p dpfm-core -p dpfm-search \
    --example chapter_listing --example million --example view_budget
python3 -B scripts/chapter_ci.py --collect "${1:?output path outside the checkout}"
