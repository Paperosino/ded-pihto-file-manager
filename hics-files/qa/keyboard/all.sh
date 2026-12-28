#!/usr/bin/env bash
# REQ-KBD-092. Keep the four independent fixture sets separate and bounded.
set -euo pipefail
umask 077
mkdir "$2"
for suite in navigation rename surfaces routes; do
    bash "qa/keyboard/$suite.sh" "$1" "$2/$suite"
done
python3 -B qa/keyboard/keymap.py --basic "$2"
