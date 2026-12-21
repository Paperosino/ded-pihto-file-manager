#!/usr/bin/env bash
set -euo pipefail
cargo build --offline --locked -p hics-fm-search --example idle_acceptance
# This probe isolates the UPower branch. Host load after a workspace build
# can otherwise pause the worker before its first D-Bus request.
load=$(mktemp "${TMPDIR:?}/idle-load.XXXXXXXX")
trap 'rm -f -- "$load"' EXIT
printf '0.00 0.00 0.00 1/100 1\n' >"$load"
bwrap --die-with-parent --ro-bind / / --dev /dev --bind "$TMPDIR" "$TMPDIR" --ro-bind "$load" /proc/loadavg \
    python3 -B scripts/idle-acceptance.py
