#!/usr/bin/env bash
set -euo pipefail
binary=$(realpath "$1")
base=$(realpath -m "$2")
umask 077
mkdir "$base"
g++ -shared -fPIC -o "$base/probe.so" qa/paste-focus/probe.cpp $(pkg-config --cflags --libs Qt6Quick Qt6Test)
for mode in copy move; do
    profile="$base/$mode"
    mkdir -p "$profile"/{home,run,config,data,src}
    printf first >"$profile/src/za.txt"
    printf second >"$profile/src/zb.txt"
    (
        cd "$profile/home"
        touch a{01..90}.txt
        timeout 25 env -i HOME="$PWD" D="$profile" CASE="$mode" XDG_CONFIG_HOME="$profile/config" \
            XDG_DATA_HOME="$profile/data" XDG_RUNTIME_DIR="$profile/run" TMPDIR="$profile/run" PATH=/usr/bin LANG=ru_RU.UTF-8 \
            QT_QPA_PLATFORM=offscreen QT_QUICK_BACKEND=software LD_PRELOAD="$base/probe.so" "$binary"
    )
    test "$(cat "$profile/home/za.txt")" = first
    test "$(cat "$profile/home/zb.txt")" = second
    for name in za zb; do
        if [[ $mode == move ]]; then test ! -e "$profile/src/$name.txt"; else cmp "$profile/src/$name.txt" "$profile/home/$name.txt"; fi
    done
    echo "PASS paste focus $mode"
done
profile="$base/saved"
mkdir -p "$profile"/{home,run,config,data,scope}
g++ -shared -fPIC -o "$profile/probe.so" qa/paste-focus/saved.cpp $(pkg-config --cflags --libs Qt6Quick Qt6Test)
printf content >"$profile/scope/needle #1.txt"
touch "$profile/scope/excluded.txt"
cat >"$profile/home/test.hicsquery" <<QUERY
[[search]]
id="fixture"
name="My results"
scope="subtree:$profile/scope"
query="needle"
icon="folder"
show_in_places=false
QUERY
(
    cd "$profile/home"
    timeout 25 env -i HOME="$PWD" D="$profile" XDG_CONFIG_HOME="$profile/config" \
        XDG_DATA_HOME="$profile/data" XDG_RUNTIME_DIR="$profile/run" TMPDIR="$profile/run" PATH=/usr/bin LANG=ru_RU.UTF-8 \
        QT_QPA_PLATFORM=offscreen QT_QUICK_BACKEND=software LD_PRELOAD="$profile/probe.so" "$binary"
)
cmp "$profile/scope/needle #1.txt" "$profile/home/needle #1.txt"
test ! -e "$profile/home/excluded.txt"
echo 'PASS portable query drag to local folder'
