#!/usr/bin/env bash
set -euo pipefail
binary=$(realpath "$1")
base=$(realpath -m "$2")
umask 077
mkdir "$base"
g++ -shared -fPIC -o "$base/probe.so" qa/drop-routing/probe.cpp $(pkg-config --cflags --libs Qt6Quick Qt6Test)
second=$(mktemp -d "${HICS_FM_TEST_SECOND_FS:?}/.drop-fixture.XXXXXXXX")
trap 'rm -f -- "$second/payload.txt"; rmdir -- "$second"' EXIT
test "$(stat -c %d "$second")" != "$(stat -c %d "$base")"
for mode in http https mixed credentials stale trash ctrl shift link same cross; do
    profile="$base/$mode"
    mkdir -p "$profile"/{home,run,config,data,src}
    python3 -B scripts/view_profile.py "$profile/config" --name-order
    src="$profile/src/payload.txt"
    if [[ $mode == cross ]]; then src="$second/payload.txt"; fi
    printf 'drop-test-%s' "$mode" >"$src"
    (
        cd "$profile/home"
        touch anchor
        if [[ $mode == stale ]]; then mkdir aaa bbb; fi
        timeout 25 env -i HOME="$PWD" D="$profile" CASE="$mode" SRC="$src" XDG_CONFIG_HOME="$profile/config" \
            XDG_DATA_HOME="$profile/data" XDG_RUNTIME_DIR="$profile/run" TMPDIR="$profile/run" PATH=/usr/bin LANG=ru_RU.UTF-8 \
            QT_QPA_PLATFORM=offscreen QT_QUICK_BACKEND=software LD_PRELOAD="$base/probe.so" "$binary"
    )
    case $mode in
        http|https|mixed|credentials|stale)
            test "$(cat "$src")" = "drop-test-$mode"
            test ! -e "$profile/home/payload.txt"
            test ! -e "$profile/home/bbb/payload.txt"
            echo "PASS drop $mode"
            continue;;
        same|cross) dest="$profile/home/payload.txt";;
        *) dest="$profile/data/Trash/files/payload.txt"
           grep -Fqx "Path=$src" "$profile/data/Trash/info/payload.txt.trashinfo";;
    esac
    test "$(cat "$dest")" = "drop-test-$mode"
    if [[ $mode == cross ]]; then cmp "$src" "$dest"; else test ! -e "$src"; fi
    echo "PASS drop $mode"
done
