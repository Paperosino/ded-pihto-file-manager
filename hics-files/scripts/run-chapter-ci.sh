#!/usr/bin/env bash
# Run only in a clean checkout. The caller serializes heavy work.
set -euo pipefail
: "${CARGO_TARGET_DIR:?}" "${HICS_CHAPTER_EXT4:?}" "${TMPDIR:?}"
test "$(findmnt -no FSTYPE -T "$HICS_CHAPTER_EXT4")" = ext4
test "$(findmnt -no FSTYPE -T "$TMPDIR")" = btrfs
python3 -B scripts/test-chapter-bench.py
python3 -B scripts/chapter_bench.py --coverage >/dev/null
cargo build --locked --offline -p hics-fm-app --message-format=json-render-diagnostics |
    python3 -B scripts/check-qml-type-inventory.py --strict --cargo-json
cargo build --locked --offline -p hics-fm-backend-local -p hics-fm-vfs -p hics-fm-ops -p hics-fm-search \
    --example chapter_ops --example cache_latency --example chapter_index \
    --example attribute_pressure --example idle_acceptance
cargo build --locked --offline --release -p hics-fm-testkit
cargo build --locked --offline --release -p hics-fm-backend-local -p hics-fm-core -p hics-fm-search \
    --example chapter_listing --example million --example mime_names --example uri_clone \
    --example view_budget --example batch_preview_bench
python3 -B scripts/chapter_ci.py --collect "${1:?output path outside the checkout}"
