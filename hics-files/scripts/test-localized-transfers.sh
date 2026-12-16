#!/usr/bin/env bash
# Real refresh, publication and source substitution. Exercise both stat providers.
set -euo pipefail
app=${1:?expected hics-fm-app}
out=${2:?expected output directory}
mkdir -p "$out"
for lang in ru en; do
    for mode in COPY_GUARD RENAME_GUARD MKDIR REFRESH; do
        env HICS_FM_UI_LANGUAGE="$lang" "HICS_FM_SMOKE_$mode=1" python3 -B scripts/gui-smoke.py \
            --binary "$app" --output "$out/$lang-$mode.png"
    done
    HICS_FM_UI_LANGUAGE="$lang" HICS_FM_SMOKE_COPY_JOB=1 HICS_FM_SMOKE_COPY_REPORT=1 \
        HICS_FM_SMOKE_ERROR_EXPORT=1 python3 -B scripts/gui-smoke.py \
        --binary "$app" --output "$out/$lang-errors.png"
    HICS_FM_UI_LANGUAGE="$lang" HICS_FM_SMOKE_COPY_JOB=1 HICS_FM_SMOKE_COPY_REPORT=1 \
        HICS_FM_SMOKE_COPY_RENAME=1 HICS_FM_SMOKE_REPORT_PAGES=1 python3 -B scripts/gui-smoke.py \
        --binary "$app" --output "$out/$lang-pages.png"
done
for mode in MKDIR REFRESH; do
    env HICS_FM_DISABLE_IO_URING=1 "HICS_FM_SMOKE_$mode=1" python3 -B scripts/gui-smoke.py \
        --binary "$app" --output "$out/fallback-$mode.png"
done
