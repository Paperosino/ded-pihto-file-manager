#!/usr/bin/env bash
# Exercise the packaged app, including visible shortcut overrides and split navigation.
set -euo pipefail
app=${1:?pass hics-fm-app}
out=${2:?pass a fresh disk-backed directory}
mkdir -p "$out"
run_probe() {
    local label=$1
    shift
    env HICS_FM_SMOKE_PALETTE=1 "$@" python3 -B scripts/gui-smoke.py \
        --binary "$app" --output "$out/$label.png" >"$out/$label.log" 2>&1 || {
        cat "$out/$label.log" >&2
        return 1
    }
    if grep -F 'Binding loop detected for property "actions"' "$out/$label.log" >&2; then
        return 1
    fi
    grep -F 'PASS command palette' "$out/$label.log"
}
mode=${3:-all}
case "$mode" in
    all|functional|benchmark) ;;
    *) echo "expected all, functional or benchmark" >&2; exit 2 ;;
esac
if [[ $mode != benchmark ]]; then
    for lang in en ru; do
        run_probe "$lang" HICS_FM_UI_LANGUAGE="$lang"
        run_probe "zoom-$lang" HICS_FM_UI_LANGUAGE="$lang" HICS_FM_PALETTE_ZOOM=1
        grep -F "PASS command palette zoom via keyboard and reset via pointer" "$out/zoom-$lang.log"
        run_probe "routes-$lang" HICS_FM_UI_LANGUAGE="$lang" HICS_FM_PALETTE_ROUTES=1
        grep -F 'PASS F11 and command palette fullscreen' "$out/routes-$lang.log"
    done
    run_probe narrow HICS_FM_UI_LANGUAGE=ru HICS_FM_SMOKE_NARROW=1
fi
if [[ $mode == functional ]]; then exit 0; fi
for i in 1 2 3 4 5; do
    run_probe "bench-$i" HICS_FM_PALETTE_BENCH=1
    awk '/palette interactive us/ { seen++; print; if ($NF > 30000) exit 1 } END { if (seen != 1) exit 1 }' "$out/bench-$i.log"
done
