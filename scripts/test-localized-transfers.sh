#!/usr/bin/env bash
# Real refresh, publication and source substitution. Exercise both stat providers.
set -euo pipefail
app=${1:?expected dpfm-app}
out=${2:?expected output directory}
mkdir -p "$out"
for lang in ru en; do
    for mode in COPY_GUARD RENAME_GUARD MKDIR REFRESH; do
        env DPFM_UI_LANGUAGE="$lang" "DPFM_SMOKE_$mode=1" python3 -B scripts/gui-smoke.py \
            --binary "$app" --output "$out/$lang-$mode.png"
    done
    DPFM_UI_LANGUAGE="$lang" DPFM_SMOKE_COPY_JOB=1 DPFM_SMOKE_COPY_REPORT=1 \
        DPFM_SMOKE_ERROR_EXPORT=1 python3 -B scripts/gui-smoke.py \
        --binary "$app" --output "$out/$lang-errors.png"
    DPFM_UI_LANGUAGE="$lang" DPFM_SMOKE_COPY_JOB=1 DPFM_SMOKE_COPY_REPORT=1 \
        DPFM_SMOKE_COPY_RENAME=1 DPFM_SMOKE_REPORT_PAGES=1 python3 -B scripts/gui-smoke.py \
        --binary "$app" --output "$out/$lang-pages.png"
done
for mode in MKDIR REFRESH; do
    env DPFM_DISABLE_IO_URING=1 "DPFM_SMOKE_$mode=1" python3 -B scripts/gui-smoke.py \
        --binary "$app" --output "$out/fallback-$mode.png"
done
