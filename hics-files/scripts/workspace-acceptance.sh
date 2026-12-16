#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")/.."
export TMPDIR="${TMPDIR:-/var/tmp/dpfm/tmp}"
export CARGO_TARGET_DIR="${CARGO_TARGET_DIR:-$PWD/target}"
export HICS_FM_TEST_SECOND_FS="${HICS_FM_TEST_SECOND_FS:-$(git rev-parse --show-toplevel)}"
mkdir -p "$TMPDIR" /var/tmp/dpfm
case "$(findmnt -n -o FSTYPE -T "$TMPDIR")" in
    tmpfs|ramfs) echo "Disk-backed TMPDIR required" >&2; exit 1 ;;
esac
exec 9>/var/tmp/dpfm/qa.lock
flock -w 900 9
bash .githooks/pre-commit
bash scripts/update-translations.sh --check
python3 -B scripts/test-check-translations.py
cargo clippy --workspace --all-targets --all-features --offline --locked -- -D warnings
cargo test --locked --offline -p hics-fm-vfs --example registry
cargo test --locked --offline -p hics-fm-vfs --doc
python3 -B scripts/test-perf-gate.py
python3 -B scripts/perf_gate.py --validate
python3 -B scripts/test-check-test-suite.py
python3 -B scripts/test-copy-messages.py
bash scripts/check-deps-graph.sh
bash scripts/test-mount-cache.sh
cargo build --offline --locked -p hics-fm-cli
python3 -B scripts/test-archive-reader.py "$CARGO_TARGET_DIR/debug/hics-fm-cli"
python3 -B scripts/test-archive-extract.py "$CARGO_TARGET_DIR/debug/hics-fm-cli"
python3 -B scripts/test-headless-cli.py "$CARGO_TARGET_DIR/debug/hics-fm-cli"
if [[ ${HICS_FM_TEST_IO_URING:-0} == 1 ]]; then
    python3 -B scripts/test-stat-batch.py "$CARGO_TARGET_DIR/debug/hics-fm-cli"
    python3 -B scripts/test-volume-probe.py "$CARGO_TARGET_DIR/debug/hics-fm-cli"
    HICS_FM_RSS_LISTING=1 cargo test --offline --locked -p hics-fm-backend-local --lib streaming_dirents_retain_only_bounded_batches -- --nocapture
fi
python3 -B scripts/test-own-metadata.py "$CARGO_TARGET_DIR/debug/hics-fm-cli"
python3 -B scripts/check-uri-properties.py
python3 -Bu scripts/check-test-suite.py --ci
python3 -B scripts/check-workspace-build.py
if [[ "${GITHUB_EVENT_NAME:-local}" == schedule ]]; then
  cargo test --offline --locked -p hics-fm-vfs --test task_lifetime -- --nocapture
fi
out=$(mktemp -d "$TMPDIR/file-locales.XXXXXXXX")
trap 'rm -rf -- "$out"' EXIT
bash scripts/test-file-locales.sh "$CARGO_TARGET_DIR/debug/hics-fm-app" "$out"
bash scripts/test-model-publication.sh "$CARGO_TARGET_DIR/debug/hics-fm-app" "$out/model"
bash scripts/test-localized-transfers.sh "$CARGO_TARGET_DIR/debug/hics-fm-app" "$out/transfers"
for lang in en ru; do
  HICS_FM_UI_LANGUAGE=$lang HICS_FM_SMOKE_RECOVERY_NAV=1 python3 -B scripts/gui-smoke.py \
    --binary "$CARGO_TARGET_DIR/debug/hics-fm-app" --journal-fixture pending --output "$out/$lang-pending.png"
  HICS_FM_UI_LANGUAGE=$lang python3 -B scripts/gui-smoke.py \
    --binary "$CARGO_TARGET_DIR/debug/hics-fm-app" --journal-fixture corrupt --output "$out/$lang-corrupt.png"
done
HICS_FM_SMOKE_NAV=1 HICS_FM_SMOKE_NARROW=1 HICS_FM_UI_LANGUAGE=ru \
  python3 -B scripts/gui-smoke.py --binary "$CARGO_TARGET_DIR/debug/hics-fm-app" --output "$out/breadcrumbs.png"
HICS_FM_SMOKE_FOCUS=1 python3 -B scripts/gui-smoke.py --binary "$CARGO_TARGET_DIR/debug/hics-fm-app" --output "$out/focus.png"
HICS_FM_SMOKE_PERMISSIONS=1 python3 -B scripts/gui-smoke.py --binary "$CARGO_TARGET_DIR/debug/hics-fm-app" --output "$out/permissions.png"
bash scripts/test-command-palette.sh "$CARGO_TARGET_DIR/debug/hics-fm-app" "$out/palette" functional
bash scripts/test-accessible-rows.sh "$CARGO_TARGET_DIR/debug/hics-fm-app" "$out/accessibility"
HICS_FM_SMOKE_PROPERTIES=1 HICS_FM_TEST_OWN_META=1 HICS_FM_UI_LANGUAGE=ru python3 -B scripts/gui-smoke.py --binary "$CARGO_TARGET_DIR/debug/hics-fm-app" --output "$out/metadata.png"
export HICS_FM_SMOKE_PROPERTIES=1 HICS_FM_SMOKE_PROPERTIES_EXACT=1 HICS_FM_TEST_EXTENDED_PROPERTIES=1
HICS_FM_UI_LANGUAGE=ru HICS_FM_TEST_PROPERTIES_ERRORS=1 HICS_FM_TEST_SYNTHETIC_LABEL=1 \
  python3 -B scripts/gui-smoke.py --binary "$CARGO_TARGET_DIR/debug/hics-fm-app" --output "$out/label.png"
HICS_FM_TEST_MANY_ATTRIBUTES=1 \
  python3 -B scripts/gui-smoke.py --binary "$CARGO_TARGET_DIR/debug/hics-fm-app" --output "$out/many.png"
unset HICS_FM_SMOKE_PROPERTIES HICS_FM_SMOKE_PROPERTIES_EXACT HICS_FM_TEST_EXTENDED_PROPERTIES
for mode in absent readonly; do
  python3 -B scripts/view-state-smoke.py --binary "$CARGO_TARGET_DIR/debug/hics-fm-app" --output "$out/$mode" --degraded "$mode"
done
for sig in SIGTERM SIGINT; do
  python3 -B scripts/view-state-smoke.py --binary "$CARGO_TARGET_DIR/debug/hics-fm-app" --output "$out/$sig" --session --signal "$sig"
done
