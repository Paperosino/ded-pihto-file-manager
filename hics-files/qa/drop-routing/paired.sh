#!/usr/bin/env bash
# REQ-KBD-001. Separate profiles, identical paths inside each sandbox.
set -euo pipefail
umask 077
app=$(realpath -e "$1")
out=$(realpath -m "$2")
mkdir "$out"
export TMPDIR="$out"
for driver in probe paste-keys; do
    g++ -shared -fPIC -o "$out/$driver.so" "qa/drop-routing/$driver.cpp" $(pkg-config --cflags --libs Qt6Quick Qt6Test)
done
for mode in copy move link; do
    for route in drop keys; do
        fixture="$out/$mode-$route"
        mkdir -p "$fixture"/{home,run,config,data,state,cache,src,storage}
        chmod 1777 "$fixture/storage"
        python3 -B scripts/view_profile.py "$fixture/config"
        src=/work/src
        anchor=home/anchor
        if [[ $mode == move ]]; then
            src=/work/home/anchor/src
            mkdir -p "$fixture/${src#/work/}"
            anchor=home/anchor/guard
        fi
        printf 'anchor' >"$fixture/$anchor"
        printf 'paired\000payload\377\n' >"$fixture/${src#/work/}/payload.txt"
        stat -c '%d:%i' "$fixture/${src#/work/}/payload.txt" >"$fixture/before"
        driver=paste-keys
        action=$mode
        if [[ $route == drop ]]; then
            driver=probe
            action=file-$mode
        fi
        timeout 40 bwrap --die-with-parent --unshare-all --new-session --ro-bind /usr /usr \
            --ro-bind-try /var/cache/fontconfig /var/cache/fontconfig --symlink usr/lib /lib --symlink usr/lib /lib64 \
            --ro-bind /etc /etc --proc /proc --dev /dev --ro-bind "$app" /app --ro-bind "$out/$driver.so" /probe.so \
            --bind "$fixture" /work --bind "$fixture/storage" /var/tmp --bind "$fixture/storage" /tmp --chdir /work/home \
            /usr/bin/env -i HOME=/work/home D=/work SRC="$src/payload.txt" CASE="$action" XDG_STATE_HOME=/work/state \
            XDG_CONFIG_HOME=/work/config XDG_DATA_HOME=/work/data XDG_CACHE_HOME=/work/cache XDG_RUNTIME_DIR=/work/run \
            TMPDIR=/work/run PATH=/usr/bin LANG=en_US.UTF-8 QT_QPA_PLATFORM=offscreen QT_QUICK_BACKEND=software \
            LD_PRELOAD=/probe.so /app >"$fixture/run.log" 2>&1 || { tail -30 "$fixture/run.log" >&2; exit 1; }
        if grep -E 'hics-fm-qml:|Ambiguous shortcut' "$fixture/run.log" >&2; then exit 1; fi
    done
    python3 -B qa/drop-routing/paired.py "$out" "$mode"
done
