#!/usr/bin/env bash
# Real desktop UI on the software renderer. Keep portal/GPU integration tests separate.
set -euo pipefail
app=${1:?pass hics-fm-app}
out=${2:?pass a fresh output directory}
mkdir -p "$out"
unset DISPLAY WAYLAND_DISPLAY
probe() {
    local label=$1
    shift
    env "$@" python3 -B scripts/gui-smoke.py --binary "$app" --output "$out/$label.png"
}
probe trash-undo HICS_FM_SMOKE_TRASH=1 HICS_FM_TEST_TRASH_UNDO=1
probe restore HICS_FM_SMOKE_RESTORE=1
probe purge HICS_FM_SMOKE_TRASH=1 HICS_FM_TEST_PURGE=1
probe batches HICS_FM_TEST_LIST_BATCHES=1
probe prefix HICS_FM_SMOKE_TYPEAHEAD=1 HICS_FM_TEST_PREFIX_10K=1
for mode in VIEWSTATE TYPEAHEAD FILTER FILTER_RETAIN COLUMNS VIEWMODES COLUMNS_STRESS; do
    probe "$mode" "HICS_FM_SMOKE_$mode=1"
done
for scale in 1 1.5 2; do
    probe "header-$scale" "QT_SCALE_FACTOR=$scale" HICS_FM_SMOKE_HEADER_GEOMETRY=1
done
python3 -B - "$out" <<'PY'
from pathlib import Path
import struct
import sys
root = Path(sys.argv[1])
def size(scale):
    with (root / f"header-{scale}.png").open("rb") as frame:
        header = frame.read(24)
    assert header[:8] == b"\x89PNG\r\n\x1a\n", scale
    return struct.unpack(">II", header[16:24])
base = size(1)
for scale in (1.5, 2):
    actual = size(scale)
    assert actual == tuple(round(n*scale) for n in base), (scale, base, actual)
print("PASS: delegate and header geometry checked at DPR 1, 1.5 and 2")
PY
python3 -B scripts/view-state-smoke.py --binary "$app" --output "$out/state"
