#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")/.."
python3 -B scripts/check-hics-isolation.py
bash scripts/test-palette.sh
echo 'PASS shell palette and absent-shell fallback'
