#!/usr/bin/env bash
set -euo pipefail
binary=$(realpath "$1")
base=$(realpath -m "$2")
umask 077
mkdir "$base"
bash scripts/test-file-locales.sh "$binary" "$base/locales"
echo 'PASS byte and locale collation'
HICS_FM_SMOKE_VIEWMODES=1 python3 -B scripts/gui-smoke.py --binary "$binary" --output "$base/modes.png"
echo 'PASS shift secondary sort'
