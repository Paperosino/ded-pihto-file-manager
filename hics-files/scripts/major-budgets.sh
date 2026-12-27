#!/usr/bin/env bash
# Called under qa.lock by major_gate.py on an isolated, disposable PR runner.
set -euo pipefail
set -C
: "${1:?chapter report path}" "${HICS_CHAPTER_EXT4:?}" "${CARGO_TARGET_DIR:?}" "${HICS_PERF_BASELINE:?}"
t7="${1%.json}-t7.json"
archive="${1%.json}-archive.json"
for report in "$t7" "$archive"; do
    [[ ! -e "$report" && ! -L "$report" ]] || exit 1
done
failed=0
python3 -B scripts/perf_gate.py --check --baseline "$HICS_PERF_BASELINE" >"$t7" || failed=1
test -s "$t7" || failed=1

# Give the archive suite its own ext4 data path. Keep Cargo and harness
# temporaries on the runner's ordinary disk. Never accept a missing report.
cargo build --offline --locked --release -p hics-fm-cli --bin hics-fm-cli
cargo build --offline --locked --release -p hics-fm-backend-local --example hics-fm-bench
TMPDIR="$HICS_CHAPTER_EXT4" "$CARGO_TARGET_DIR/release/examples/hics-fm-bench" archive >"$archive" || failed=1
python3 -B scripts/check-archive-budgets.py "$archive" || failed=1
exit "$failed"
