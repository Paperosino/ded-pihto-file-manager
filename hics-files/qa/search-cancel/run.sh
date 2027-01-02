#!/usr/bin/env bash
# REQ-UX-003: criterion 16, long search and stale queued delivery.
set -euo pipefail
umask 077
[[ $# == 2 ]] || exit 2
app=$(realpath -e "$1")
out=$(realpath -m "$2")
case "$(findmnt -no FSTYPE -T "$(dirname "$out")")" in tmpfs|ramfs|"") exit 1 ;; esac
cd "$(dirname "$0")/../.."
mkdir "$out"
export TMPDIR="$out"
preload=/probe.so
source qa/ux-motion/platform.sh
g++ -std=c++20 -shared -fPIC -Wall -Wextra -Werror qa/search-cancel/probe.cpp \
    -o "$out/probe.so" $(pkg-config --cflags --libs Qt6Quick Qt6Test) -ldl
sha256sum "$app" "$out/probe.so" > "$out/inputs.sha256"
for mode in button escape; do
    d="$out/$mode"
    mkdir -p "$d"/{home/gated,run,config,data,cache,state,storage}
    chmod 1777 "$d/storage"
    python3 -B scripts/view_profile.py "$d/config"
    printf '\n[search.index]\nenabled = false\n' >> "$d/config/hics-fm/config.toml"
    touch "$d/home/gated/"{oldhit,freshhit}.txt
    timeout -k 3 45 bwrap --die-with-parent --unshare-all --new-session --cap-drop ALL \
        --ro-bind /usr /usr --ro-bind-try /var/cache/fontconfig /var/cache/fontconfig \
        --symlink usr/lib /lib --symlink usr/lib /lib64 --ro-bind /etc /etc --proc /proc --dev /dev \
        --ro-bind "$app" /app --ro-bind "$out/probe.so" /probe.so --bind "$d" /work \
        --bind "$d/storage" /var/tmp --bind "$d/storage" /tmp "${display[@]}" --chdir /work/home \
        /usr/bin/env -i HOME=/work/home MODE="$mode" XDG_STATE_HOME=/work/state XDG_CACHE_HOME=/work/cache \
        XDG_CONFIG_HOME=/work/config XDG_DATA_HOME=/work/data XDG_RUNTIME_DIR=/work/run TMPDIR=/work/run \
        HICS_FM_UI_LANGUAGE=en QT_SCALE_FACTOR=1 QT_FORCE_STDERR_LOGGING=1 PATH=/usr/bin LANG=en_US.UTF-8 "${platform[@]}" LD_PRELOAD="$preload" /app >"$d/probe.log" 2>&1 || {
            tail -30 "$d/probe.log" >&2
            exit 1
        }
    if grep -E 'hics-fm-qml:|Ambiguous shortcut|ReferenceError:|TypeError:|^FAIL ' "$d/probe.log" >&2; then exit 1; fi
    python3 -B qa/search-cancel/verify.py "$d"
done
sha256sum --check --status "$out/inputs.sha256"
echo 'PASS UX003 search button escape frame retry stale-reply'
