#!/usr/bin/env bash
# REQ-TEST-082. Mandatory K-01..K-15 and M-01..M-15 gate for acceptance.
# Caller holds qa.lock. APP is the built application; RUN is a fresh directory.
set -euo pipefail
umask 077
app=$(realpath -e "$1")
run=$(realpath -m "$2")
mkdir -m 700 "$run"
bash qa/keyboard/live.sh "$app" "$run"
python3 -B qa/keyboard/km.py "$run/km" --run-id "$(basename "$run")" --app "$app"
