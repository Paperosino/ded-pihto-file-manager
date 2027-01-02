#!/usr/bin/env bash
# Run with a disk-backed TMPDIR. Keep message, collation and time categories independent.
set -euo pipefail
app=${1:?pass dpfm-app}
out=${2:?pass a fresh output directory}
mkdir -p "$out"
unset LC_ALL DPFM_UI_LANGUAGE DPFM_SIZE_UNITS
for spec in 'C ru fr:ru_RU.UTF-8:en en_US.UTF-8 bytes' 'ru_RU.UTF-8 en zz:en-US:ru ru_RU.UTF-8 natural' 'POSIX en en ru_RU.UTF-8 bytes'; do
    read -r col msg pref lang sort <<<"$spec"
    python3 -B scripts/host-locale.py "$col" "$lang" || {
        status=$?
        if [[ $status == 77 ]]; then continue; fi
        exit "$status"
    }
    LANGUAGE="$pref" LANG="$lang" LC_TIME="$lang" LC_COLLATE="$col" \
        DPFM_SMOKE_COLLATION="$sort" DPFM_SMOKE_LANGUAGE="$msg" \
        python3 -B scripts/gui-smoke.py --binary "$app" --output "$out/$col.png"
done
for reverse in 0 1; do
    DPFM_REVERSE_FIXTURE="$reverse" DPFM_UI_LANGUAGE=en DPFM_SMOKE_COLLATION=ties \
        python3 -B scripts/gui-smoke.py --binary "$app" --output "$out/ties-$reverse.png"
done
for lang in ru en; do
    DPFM_SIZE_UNITS=bytes DPFM_SMOKE_SPARSE=1 DPFM_UI_LANGUAGE="$lang" \
        python3 -B scripts/gui-smoke.py --binary "$app" --output "$out/$lang-SPARSE-bytes.png"
    DPFM_SIZE_UNITS=bytes DPFM_SMOKE_NARROW=1 DPFM_SMOKE_FORMAT=1 DPFM_UI_LANGUAGE="$lang" \
        python3 -B scripts/gui-smoke.py --binary "$app" --output "$out/$lang-FORMAT-bytes.png"
    for mode in CAPTION FORMAT SPARSE MALFORMED FILE_TYPES; do
        env "DPFM_SMOKE_$mode=1" DPFM_UI_LANGUAGE="$lang" \
            python3 -B scripts/gui-smoke.py --binary "$app" --output "$out/$lang-$mode.png"
    done
done
