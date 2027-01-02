#!/usr/bin/env bash
set -euo pipefail
binary=$(realpath "$1")
out=$(realpath -m "$2")
umask 077
mkdir "$out"
python3 -B scripts/view-state-smoke.py --binary "$binary" --output "$out/session" --session --signal SIGTERM
for pause in 1 0; do
    DPFM_SMOKE_COPY_JOB=1 DPFM_SMOKE_COPY_BACKGROUND=1 DPFM_SMOKE_COPY_LONG=1 \
    DPFM_TEST_COPY_PAUSE="$pause" DPFM_TEST_TERMINATE_COPY=1 DPFM_UI_LANGUAGE=en \
    python3 -B scripts/gui-smoke.py --binary "$binary" --output "$out/copy-$pause.png"
done
