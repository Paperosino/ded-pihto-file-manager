#!/usr/bin/env bash
# REQ-TEST-082. Caller holds qa.lock. One private seat per suite, no host input.
set -euo pipefail
umask 077
runtime=${HICS_AT_QT_RUNTIME:-/var/tmp/dpfm/hics-qt-wayland-v2-6.12.1/runtime}
app=$(realpath -e "$1")
run=$(realpath -m "$2")
mkdir -m 700 "$run/km"
work=$(mktemp -d "$run/seat.XXXXXXXX")
trap 'rm -rf -- "$work"' EXIT
failed=0
for suite in controls grid keys; do
    mkdir "$work/$suite" "$run/failures-$suite"
    timeout -k 5 150 env -i HOME="$work/$suite" TMPDIR="$work/$suite" PATH="$PATH" \
        HICS_AT_QT_RUNTIME="$runtime" XDG_RUNTIME_DIR="$work/$suite" HICS_AT_FAILURES="$run/failures-$suite" GIO_USE_VFS=local LANG=C.UTF-8 \
        dbus-run-session -- bash -eu -c '
            /usr/lib/at-spi2-registryd &
            registry=$!
            trap "kill $registry 2>/dev/null || true" EXIT
            python3 -B scripts/test-virtual-rows.py "$1" --km "$2" "$3"
        ' -- "$app" "$suite" "$run/km" >"$run/$suite.log" 2>&1 || {
        tail -16 "$run/$suite.log" >&2
        failed=1
    }
done
python3 -B qa/keyboard/km.py "$run/km" --run-id "$(basename "$run")" --app "$app"
exit "$failed"
