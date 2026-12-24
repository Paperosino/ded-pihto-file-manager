#!/usr/bin/env bash
set -euo pipefail
umask 077
app=$(realpath "$1")
out=$(realpath -m "$2")
mkdir "$out"
g++ -std=c++20 -Wall -Wextra -Werror -fPIC -shared qa/interaction/lifecycle.cpp -o "$out/lifecycle.so" $(pkg-config --cflags --libs Qt6Quick Qt6Test)
for rtl in 0 1; do
    for channel in keyboard mouse; do
        dir="$out/$channel-$rtl"
        mkdir -p "$dir"/{home,run,config,data,cache,state}
        printf 'fixture-193' >"$dir/home/original.txt"
        (
            cd "$dir/home"
            timeout 40 env -i HOME="$PWD" XDG_RUNTIME_DIR="$dir/run" TMPDIR="$dir/run" PATH=/usr/bin \
                XDG_STATE_HOME="$dir/state" XDG_DATA_HOME="$dir/data" XDG_CACHE_HOME="$dir/cache" \
                XDG_CONFIG_HOME="$dir/config" LANG=en_US.UTF-8 QT_QPA_PLATFORM=offscreen QT_QUICK_BACKEND=software \
                LD_PRELOAD="$out/lifecycle.so" CHANNEL="$channel" HICS_FM_FORCE_RTL="$rtl" ARTIFACT="$dir" \
                "$app" >"$dir/app.log" 2>&1
        ) || { tail -20 "$dir/app.log"; exit 1; }
        if grep -E 'Binding loop|ReferenceError|TypeError' "$dir/app.log"; then exit 1; fi
        test -s "$dir/properties.png" && test -s "$dir/undo.png" || exit 1
        test "$(cat "$dir/home/done.txt")" = fixture-193
        test ! -e "$dir/home/original.txt"
        grep -Fx "PASS lifecycle $channel rtl=$rtl properties rename trash undo" "$dir/app.log"
    done
done
