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
python3 -B scripts/test-fixture-checks.py
# REQ-ENG-032: check production binaries and libraries separately from test fixtures.
cargo clippy --workspace --lib --bins --offline --locked -- -D warnings -D clippy::let_underscore_must_use
cargo clippy --workspace --all-targets --all-features --offline --locked -- -D warnings
cargo test --locked --offline -p hics-fm-vfs --example registry
cargo test --locked --offline -p hics-fm-vfs --doc
python3 -B scripts/test-perf-gate.py
python3 -B scripts/test-copy-perf.py
python3 -B scripts/perf_gate.py --validate
python3 -B scripts/test-check-test-suite.py
python3 -B scripts/test-release-ticket.py
python3 -B qa/release/acceptance.py
python3 -B scripts/test-deprecation.py
python3 -B scripts/check_deprecation.py
python3 -B qa/deprecation/acceptance.py
python3 -B qa/api-010/acceptance.py
python3 -B qa/api-013/acceptance.py
python3 -B qa/api-014/acceptance.py
python3 -B qa/api-015/acceptance.py
python3 -B scripts/check-requirements.py
python3 -B scripts/test-requirement-anchors.py
python3 -B scripts/test-copy-messages.py
python3 -B scripts/check-recovery-titles.py
bash scripts/check-deps-graph.sh
bash scripts/test-mount-cache.sh
bash scripts/test-trash-claims.sh
cargo build --offline --locked -p hics-fm-cli
python3 -B scripts/test-cli-metadata.py
python3 -B scripts/test-archive-reader.py "$CARGO_TARGET_DIR/debug/hics-fm-cli"
python3 -B scripts/test-archive-extract.py "$CARGO_TARGET_DIR/debug/hics-fm-cli"
python3 -B scripts/test-headless-cli.py "$CARGO_TARGET_DIR/debug/hics-fm-cli"
if [[ ${HICS_FM_TEST_IO_URING:-0} == 1 ]]; then
    python3 -B scripts/test-stat-batch.py "$CARGO_TARGET_DIR/debug/hics-fm-cli"
    python3 -B scripts/test-volume-probe.py "$CARGO_TARGET_DIR/debug/hics-fm-cli"
    HICS_FM_RSS_LISTING=1 cargo test --offline --locked -p hics-fm-backend-local --lib streaming_dirents_retain_only_bounded_batches -- --nocapture
fi
python3 -B scripts/test-own-metadata.py "$CARGO_TARGET_DIR/debug/hics-fm-cli"
python3 -B scripts/test-search-exclusions.py "$CARGO_TARGET_DIR/debug/hics-fm-cli"
python3 -B scripts/check-uri-properties.py
python3 -Bu scripts/check-test-suite.py --ci
python3 -B scripts/check-workspace-build.py
if [[ "${GITHUB_EVENT_NAME:-local}" == schedule ]]; then
  cargo test --offline --locked -p hics-fm-vfs --test task_lifetime -- --nocapture
fi
out=$(mktemp -d "$TMPDIR/file-locales.XXXXXXXX")
prefs=$(mktemp -d /var/tmp/dpfm/units.XXXXXXXX)
trap 'rm -rf -- "$out" "$prefs"' EXIT
python3 -B scripts/preferences-smoke.py --binary "$CARGO_TARGET_DIR/debug/hics-fm-app" --output "$prefs/ru" --language ru
python3 -B scripts/preferences-smoke.py --binary "$CARGO_TARGET_DIR/debug/hics-fm-app" --output "$prefs/en" --language en --narrow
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
HICS_FM_SMOKE_COPY_JOB=1 HICS_FM_SMOKE_COPY_TREE=1 python3 -B scripts/gui-smoke.py --copy-reflink false --binary "$CARGO_TARGET_DIR/debug/hics-fm-app" --output "$out/independent-copy.png"
HICS_FM_SMOKE_COPY_JOB=1 HICS_FM_SMOKE_COPY_RENAME=1 HICS_FM_SMOKE_COPY_REPORT=1 HICS_FM_SMOKE_REPORT_PAGES=1 python3 -B scripts/gui-smoke.py --copy-reflink false --binary "$CARGO_TARGET_DIR/debug/hics-fm-app" --output "$out/sparse-report.png"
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
python3 -B scripts/view-state-smoke.py --binary "$CARGO_TARGET_DIR/debug/hics-fm-app" --output "$prefs/geometry" --geometry
python3 -B scripts/view-state-smoke.py --binary "$CARGO_TARGET_DIR/debug/hics-fm-app" --output "$prefs/locations" --locations
for mode in list icons tree gallery; do
    python3 -B scripts/view-state-smoke.py --binary "$CARGO_TARGET_DIR/debug/hics-fm-app" --output "$prefs/history-$mode" --history "$mode"
done
for mode in absent readonly; do
  python3 -B scripts/view-state-smoke.py --binary "$CARGO_TARGET_DIR/debug/hics-fm-app" --output "$out/$mode" --degraded "$mode"
done
for sig in SIGTERM SIGINT; do
  python3 -B scripts/view-state-smoke.py --binary "$CARGO_TARGET_DIR/debug/hics-fm-app" --output "$out/$sig" --session --signal "$sig"
done
app="$CARGO_TARGET_DIR/debug/hics-fm-app"
python3 -B scripts/test-activation-errors.py "$app" "$out/open-errors"
for lang in en ru; do
  label='Tags and file metadata'
  if [[ $lang == ru ]]; then label='Теги и метаданные файла'; fi
  HICS_FM_SMOKE_MKDIR=1 HICS_FM_TEST_HISTORY_TITLE="$label" HICS_FM_UI_LANGUAGE=$lang \
    python3 -B scripts/gui-smoke.py --binary "$app" --output "$out/metadata-review-$lang.png" --journal-fixture gui-reviewed
done
python3 -B scripts/tree-trash-smoke.py --binary "$app" --output "$out/tree-trash" --language ru --narrow --reduced
python3 -B scripts/places-bookmarks-smoke.py --binary "$app" --output "$out/places-alt" --alternate-keys --narrow --reduced
python3 -B scripts/places-bookmarks-smoke.py --binary "$app" --output "$out/places-import" --import-places
for mode in TYPEAHEAD REFRESH; do
  env HICS_FM_TEST_ALT_KEYS=1 "HICS_FM_SMOKE_$mode=1" python3 -B scripts/gui-smoke.py \
    --binary "$app" --output "$out/alt-$mode.png"
done
HICS_FM_TEST_ALT_KEYS=1 HICS_FM_SMOKE_PALETTE=1 HICS_FM_PALETTE_ROUTES=1 \
  python3 -B scripts/gui-smoke.py --binary "$app" --output "$out/alt-palette.png"
