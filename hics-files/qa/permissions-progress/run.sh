#!/usr/bin/env bash
set -euo pipefail
umask 077
cd "$(dirname "$0")/../.."
app=$(realpath -e "$1")
profile="$PWD/scripts/view_profile.py"
out=$(realpath -m "$2")
case "$(findmnt -no FSTYPE -T "$(dirname "$out")")" in tmpfs|ramfs|"") exit 1 ;; esac
mkdir "$out"
sha256sum -- "$app" > "$out/app.sha256"
export TMPDIR="$out"
g++ -std=c++20 -shared -fPIC -Wall -Wextra -Werror -o "$out/probe.so" \
    qa/permissions-progress/probe.cpp $(pkg-config --cflags --libs Qt6Quick Qt6Test) -ldl
for kind in mode acl acl-escape; do
    work="$out/$kind"
    mkdir -p "$work"/{home,run,config,data,cache,state}
    python3 -B "$profile" "$work/config"
    cd "$work/home"
    printf 'permission probe\n' >fixture
    chmod 600 fixture
    flags=()
    if [[ $kind == acl* ]]; then flags+=(ACL_PROBE=1); fi
    if [[ $kind == acl-escape ]]; then flags+=(ESCAPE_PROBE=1); fi
    timeout -k 3 35 env -i HOME="$PWD" XDG_CONFIG_HOME="$work/config" XDG_CACHE_HOME="$work/cache" \
        XDG_DATA_HOME="$work/data" XDG_STATE_HOME="$work/state" XDG_RUNTIME_DIR="$work/run" TMPDIR="$work/run" \
        PATH=/usr/bin LANG=en_US.UTF-8 QT_QPA_PLATFORM=offscreen QT_QUICK_BACKEND=software \
        "${flags[@]}" dbus-run-session -- env LD_PRELOAD="$out/probe.so" "$app" \
        >"$work/probe.log" 2>&1 || { tail -40 "$work/probe.log" >&2; exit 1; }
    test "$(grep -c '^UX003 ' "$work/probe.log")" = 1
    grep "^UX003 permissions $kind " "$work/probe.log"
    grep -Fx "PASS permissions late cancel $kind" "$work/probe.log"
    test "$(stat -c %a fixture)" = 700
    cmp fixture <(printf 'permission probe\n')
    test -s "$work/pending.png"
    test -s "$work/stopping.png"
done
sha256sum --check --status "$out/app.sha256"
