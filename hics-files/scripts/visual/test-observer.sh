#!/usr/bin/env bash
# The negative fixture must trip each independent detector, not just fail loading Qt.
set -euo pipefail
cd "$(dirname "$0")"
tmp=$(mktemp -d "${TMPDIR:-/var/tmp}/qt-visual-negative.XXXXXXXX")
trap 'rm -rf -- "$tmp"' EXIT
mkdir -p "$tmp/NEGATIVE/frames"
bash build.sh "$tmp"
printf '%s\n' '{"locale":"en","cases":{"NEGATIVE":0}}' >"$tmp/run.json"
QT_QPA_PLATFORM=offscreen QT_QUICK_BACKEND=software QT_QPA_GENERIC_PLUGINS=hicsvisual \
  QT_PLUGIN_PATH="$tmp" HICS_VISUAL_DIR="$tmp/NEGATIVE/frames" HICS_FM_SMOKE_OUTPUT=negative \
  "$(qmake6 -query QT_INSTALL_BINS)/qml" negative.qml
if python3 -B audit.py "$tmp"; then
  echo "Counterexample unexpectedly accepted" >&2
  exit 1
fi
python3 -B - "$tmp/audit.json" <<'PY'
import json
from pathlib import Path
import sys
errors = json.loads(Path(sys.argv[1]).read_text())["failures"]
for expected in ("visible control outside popup", "field polarity", "sampled contrast"):
    if not any(expected in problem for problem in errors):
        raise SystemExit("missing negative control: " + expected)
print("PASS: real Qt counterexample rejected for all three reasons")
PY
