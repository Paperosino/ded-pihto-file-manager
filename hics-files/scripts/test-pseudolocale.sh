#!/usr/bin/env bash
# Build an external, disposable catalog, then verify the real QML status label.
set -euo pipefail
cd "$(dirname "$0")/.."
umask 077
export TMPDIR="${TMPDIR:-/var/tmp/dpfm/tmp}"
mkdir -p "$TMPDIR"
case "$(findmnt -n -o FSTYPE -T "$TMPDIR")" in
    tmpfs|ramfs) echo "Disk-backed TMPDIR required" >&2; exit 1 ;;
esac
work=$(mktemp -d "$TMPDIR/pseudolocale.XXXXXXXX")
trap 'rm -r -- "$work"' EXIT
python3 -B scripts/make-pseudolocale.py i18n/hics-files_ru.ts "$work/probe.ts"
"${LRELEASE:-/usr/lib/qt6/bin/lrelease}" "$work/probe.ts" -qm "$work/probe.qm"
HICS_FM_PSEUDOLOCALE="$work/probe.qm" HICS_FM_SMOKE_LANGUAGE=qps-ploc \
    python3 -B scripts/gui-smoke.py --binary "${CARGO_TARGET_DIR:-target}/debug/hics-fm-app" \
    --output "${1:-$work/status.png}" | tee "$work/probe.log"
grep -q 'PASS: pseudolocale rendered:' "$work/probe.log"
grep -Eq 'PASS: pseudolocale rendered: .*0 .*3' "$work/probe.log"
