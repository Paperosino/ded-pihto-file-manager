#!/usr/bin/env bash
# REQ-KBD-131 / REQ-OPS-140. Run from hics-files under the QA lock.
set -euo pipefail
umask 077
if [[ $# != 2 && ( $# != 3 || ${3:-} != effects ) ]]; then
    echo 'usage: bash qa/keyboard/batch-pattern.sh APP NEW_OUTPUT_DIRECTORY [effects]' >&2
    exit 2
fi
app=$(realpath -e -- "$1")
[[ -f $app && -x $app ]]
case "$(findmnt -no FSTYPE -T "$(dirname -- "$2")")" in
    ""|tmpfs|ramfs) echo "need disk-backed output parent" >&2; exit 1 ;;
esac
mkdir -- "$2"
root=$(realpath -e -- "$2")
export TMPDIR="$root"
g++ -std=c++20 -Wall -Wextra -Werror -shared -fPIC -o "$root/probe.so" \
    qa/keyboard/batch-pattern.cpp $(pkg-config --cflags --libs Qt6Quick Qt6Test)
status=0
modes=(range regex)
if [[ ${3:-} == effects ]]; then
    modes=(scope case translit conflicts)
fi
for mode in "${modes[@]}"; do
    fixture="$root/$mode"
    mkdir -p "$fixture"/{home,run,cache,config,data,state,storage}
    chmod 1777 "$fixture/storage"
    python3 -B scripts/view_profile.py "$fixture/config"
    log="$root/$mode.log"
    if timeout -k 5 90 bwrap --die-with-parent --unshare-all --new-session --cap-drop ALL \
        --ro-bind /usr /usr --ro-bind-try /var/cache/fontconfig /var/cache/fontconfig \
        --symlink usr/lib /lib --symlink usr/lib /lib64 --ro-bind /etc /etc --proc /proc --dev /dev \
        --ro-bind "$app" /app --ro-bind "$root/probe.so" /probe.so \
        --ro-bind "$PWD/qa/keyboard/batch-pattern.py" /oracle.py --bind "$fixture" /work \
        --bind "$fixture/storage" /var/tmp --bind "$fixture/storage" /tmp --chdir /work/home \
        /usr/bin/env -i HOME=/work/home CASE="$mode" XDG_STATE_HOME=/work/state \
        XDG_CACHE_HOME=/work/cache XDG_CONFIG_HOME=/work/config XDG_DATA_HOME=/work/data \
        XDG_RUNTIME_DIR=/work/run TMPDIR=/work/run PATH=/usr/bin LANG=en_US.UTF-8 HICS_FM_UI_LANGUAGE=en \
        QT_QPA_PLATFORM=offscreen QT_QUICK_BACKEND=software /usr/bin/python3 -B /oracle.py \
        >"$log" 2>&1; then
        marker="PASS keyboard batch-pattern $mode preview apply undo"
        if [[ $(grep -Fxc "$marker" "$log") == 1 ]] &&
           ! grep -E 'hics-fm-qml:|Ambiguous shortcut|ReferenceError:|TypeError:' "$log" >&2; then
            echo "$marker"
            continue
        fi
    fi
    tail -25 "$log" >&2
    status=1
done
exit "$status"
