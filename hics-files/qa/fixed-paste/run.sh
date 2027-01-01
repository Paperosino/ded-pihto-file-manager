#!/usr/bin/env bash
set -euo pipefail
binary=$(realpath "$1")
base=$(realpath -m "$2")
umask 077
mkdir "$base"
check_paste() {
    local name="$1"
    shift
    python3 -B scripts/gui-paste-smoke.py --binary "$binary" --output "$base/$name" \
        --weston-prefix "${HICS_TEST_WESTON_PREFIX:-/var/tmp/dpfm/native-clipboard-v2-deps/weston/usr}" \
        --qt-wayland-runtime /var/tmp/dpfm/hics-qt-wayland-v2-6.12.1/runtime "$@"
    echo "PASS fixed paste $name"
}
check_paste file --trigger folder --collision file
check_paste directory --trigger folder --collision directory
check_paste keyboard --trigger keyboard --collision file
check_paste copy --trigger context --as-mode Copy --collision file
check_paste link --trigger context --as-mode Link --collision file
check_paste move --trigger context --as-mode Move
check_paste cut --trigger folder --cut
