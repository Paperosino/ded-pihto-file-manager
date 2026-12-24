#!/usr/bin/env bash
set -euo pipefail
umask 077
app=$(realpath "$1")
out=$(realpath -m "$2")
mkdir "$out"
g++ -std=c++20 -Wall -Wextra -Werror -fPIC -shared qa/interaction/lifecycle.cpp -o "$out/lifecycle.so" $(pkg-config --cflags --libs Qt6Quick Qt6Test)
for mode in live restart; do
  for rtl in 0 1; do
    for channel in keyboard mouse; do
        if [[ $mode == restart && ( $rtl == 0 && $channel == mouse || $rtl == 1 && $channel == keyboard ) ]]; then continue; fi
        dir="$out/$mode-$channel-$rtl"
        mkdir -p "$dir"/{home,run,config,data,cache,state}
        printf 'fixture-193' >"$dir/home/original.txt"
        phases=(live)
        if [[ $mode == restart ]]; then phases=(checkpoint resumed); fi
        for phase in "${phases[@]}"; do
            locale=en lang=en_US.UTF-8
            if [[ $phase == resumed ]]; then locale=ru lang=ru_RU.UTF-8; fi
            (
                cd "$dir/home"
                timeout 40 env -i HOME="$PWD" XDG_RUNTIME_DIR="$dir/run" TMPDIR="$dir/run" PATH=/usr/bin \
                    XDG_STATE_HOME="$dir/state" XDG_DATA_HOME="$dir/data" XDG_CACHE_HOME="$dir/cache" \
                    XDG_CONFIG_HOME="$dir/config" LANG="$lang" PHASE="$phase" HICS_FM_UI_LANGUAGE="$locale" QT_QPA_PLATFORM=offscreen QT_QUICK_BACKEND=software \
                    LD_PRELOAD="$out/lifecycle.so" CHANNEL="$channel" HICS_FM_FORCE_RTL="$rtl" ARTIFACT="$dir" \
                    "$app" >>"$dir/app.log" 2>&1
            ) || { tail -20 "$dir/app.log"; exit 1; }
            if [[ $phase == checkpoint ]]; then
                grep -Fx 'PASS trash offer before restart' "$dir/app.log"
                test ! -e "$dir/home/done.txt"
            fi
        done
        if grep -E 'Binding loop|ReferenceError|TypeError' "$dir/app.log"; then exit 1; fi
        test -s "$dir/properties.png" && test -s "$dir/undo.png" || exit 1
        test "$(cat "$dir/home/done.txt")" = fixture-193
        test ! -e "$dir/home/original.txt"
        if [[ $mode == restart ]]; then
            grep -Fx "PASS restored trash offer $channel rtl=$rtl ru" "$dir/app.log"
        else
            grep -Fx "PASS lifecycle $channel rtl=$rtl properties rename trash undo" "$dir/app.log"
        fi
    done
  done
done
