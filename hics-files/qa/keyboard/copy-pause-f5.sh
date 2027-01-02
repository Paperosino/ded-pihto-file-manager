#!/usr/bin/env bash
# REQ-KBD-131 §8.2.3. No synthetic backend, timer injection or pointer input.
set -euo pipefail
umask 077
app=$(realpath -e "$1")
out=$(realpath -m "$2")
case "$(findmnt -no FSTYPE -T "$(dirname "$out")")" in tmpfs|ramfs|"") exit 1 ;; esac
mkdir "$out"
export TMPDIR="$out"
preload=/probe.so
source qa/ux-motion/platform.sh
mkdir -p "$out"/{home/a,home/b,run,config,data,cache,state,storage}
chmod 1777 "$out/storage"
python3 -B scripts/view_profile.py "$out/config"
printf '\n[kbd]\nscheme = "orthodox"\n[ops.copy]\nbatch_durability = "strict"\n' >>"$out/config/hics-fm/config.toml"
rows=768
PYTHONPATH=scripts python3 -B qa/keyboard/copy-pause-f5.py prepare "$out" "$rows"
flags=()
if [[ ${3:-} == center ]]; then
    flags+=(-DHICS_CENTER_TEST)
    mkdir "$out"/{conflict,denied,other,blocked,shared}
    cp -r "$out/home/a" "$out/c"
    printf existing >"$out/conflict/payload-0000.bin"
    chmod 0555 "$out/denied" "$out/blocked"
fi
g++ "${flags[@]}" -std=c++20 -Wall -Wextra -Werror -shared -fPIC -o "$out/probe.so" qa/keyboard/copy-pause-f5.cpp \
    $(pkg-config --cflags --libs Qt6Quick Qt6Test)
timeout -k 3 90 bwrap --die-with-parent --unshare-all --new-session --cap-drop ALL \
    --ro-bind /usr /usr --ro-bind-try /var/cache/fontconfig /var/cache/fontconfig \
    --symlink usr/lib /lib --symlink usr/lib /lib64 --ro-bind /etc /etc --proc /proc --dev /dev \
    --ro-bind "$app" /app --ro-bind "$out/probe.so" /probe.so --bind "$out" /work \
    --bind "$out/storage" /var/tmp --bind "$out/storage" /tmp "${display[@]}" --chdir /work/home \
    /usr/bin/env -i HOME=/work/home F5_ROWS="$rows" HICS_FM_EXPECTED_ROWS="$rows" XDG_STATE_HOME=/work/state \
    XDG_CACHE_HOME=/work/cache XDG_CONFIG_HOME=/work/config XDG_DATA_HOME=/work/data \
    XDG_RUNTIME_DIR=/work/run TMPDIR=/work/run PATH=/usr/bin LANG=en_US.UTF-8 \
    QT_FORCE_STDERR_LOGGING=1 "${platform[@]}" LD_PRELOAD="$preload" /app \
    >"$out/window.log" 2>&1 || { tail -30 "$out/window.log" >&2; exit 1; }
if grep -E 'hics-fm-qml:|Ambiguous shortcut|^FAIL |Binding loop|ReferenceError:|TypeError:' "$out/window.log" >&2; then
    exit 1
fi
for frame in paused-1 paused-2 partial; do test -s "$out/$frame.png"; done
PYTHONPATH=scripts python3 -B qa/keyboard/copy-pause-f5.py verify "$out" "$rows"
echo 'PASS keyboard F5 pause resume cancel while paused and saved report on disk'
if [[ ${3:-} == center ]]; then
    test "$(cat "$out/conflict/payload-0000.bin")" = existing
    cmp "$out/home/a/payload-0000.bin" "$out/denied/payload-0000.bin"
    test -s "$out/center.png"
    test ! -e "$out/blocked/payload-0000.bin"
    chmod 0755 "$out/blocked"
    grep -Fx "PASS operation center isolated tickets conflict failure retry and pause" "$out/window.log"
fi
