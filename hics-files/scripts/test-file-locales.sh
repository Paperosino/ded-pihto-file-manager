#!/usr/bin/env bash
# Run with a disk-backed TMPDIR. Keep message, collation and time categories independent.
set -euo pipefail
app=${1:?pass hics-fm-app}
out=${2:?pass a fresh output directory}
mkdir -p "$out"
unset LC_ALL HICS_FM_UI_LANGUAGE HICS_FM_SIZE_UNITS
for spec in 'C ru fr:ru_RU.UTF-8:en en_US.UTF-8 bytes' 'ru_RU.UTF-8 en zz:en-US:ru ru_RU.UTF-8 natural' 'POSIX en en ru_RU.UTF-8 bytes'; do
    read -r col msg pref lang sort <<<"$spec"
    python3 -B scripts/host-locale.py "$col" "$lang" || {
        status=$?
        if [[ $status == 77 ]]; then continue; fi
        exit "$status"
    }
    LANGUAGE="$pref" LANG="$lang" LC_TIME="$lang" LC_COLLATE="$col" \
        HICS_FM_SMOKE_COLLATION="$sort" HICS_FM_SMOKE_LANGUAGE="$msg" \
        python3 -B scripts/gui-smoke.py --binary "$app" --output "$out/$col.png"
done
for reverse in 0 1; do
    HICS_FM_REVERSE_FIXTURE="$reverse" HICS_FM_UI_LANGUAGE=en HICS_FM_SMOKE_COLLATION=ties \
        python3 -B scripts/gui-smoke.py --binary "$app" --output "$out/ties-$reverse.png"
done
for lang in ru en; do
    HICS_FM_SIZE_UNITS=bytes HICS_FM_SMOKE_SPARSE=1 HICS_FM_UI_LANGUAGE="$lang" \
        python3 -B scripts/gui-smoke.py --binary "$app" --output "$out/$lang-SPARSE-bytes.png"
    HICS_FM_SIZE_UNITS=bytes HICS_FM_SMOKE_NARROW=1 HICS_FM_SMOKE_FORMAT=1 HICS_FM_UI_LANGUAGE="$lang" \
        python3 -B scripts/gui-smoke.py --binary "$app" --output "$out/$lang-FORMAT-bytes.png"
    for mode in CAPTION FORMAT SPARSE MALFORMED FILE_TYPES; do
        env "HICS_FM_SMOKE_$mode=1" HICS_FM_UI_LANGUAGE="$lang" \
            python3 -B scripts/gui-smoke.py --binary "$app" --output "$out/$lang-$mode.png"
    done
done
