#!/usr/bin/env bash
# REQ-KBD-131 §8.2.4. One fresh sandbox per case, no shared input or profile.
set -euo pipefail
umask 077
app=$(realpath -e "${1:?application}")
base=$(realpath -m "${2:?new output directory}")
mkdir "$base"
export TMPDIR="$base"
case $(findmnt -no FSTYPE -T "$base") in
    btrfs|ext4) ;;
    *) echo "Use a disk-backed Btrfs or ext4 directory" >&2; exit 1 ;;
esac
g++ -std=c++20 -Wall -Wextra -Werror -fPIC -shared qa/keyboard/archive-extended.cpp \
    -o "$base/probe.so" $(pkg-config --cflags --libs Qt6Quick Qt6Test)
oracle=qa/keyboard/archive-extended.py
failed=0
for mode in zip tar.zst 7z rar4 rar5 cancel confirm extract temporary undo undo-replaced; do
    fixture="$base/$mode"
    mkdir -p "$fixture"/{home,run,cache,config,data,state,storage,tmp}
    chmod 1777 "$fixture"/{storage,tmp}
    python3 -B scripts/view_profile.py "$fixture/config"
    python3 -B "$oracle" prepare "$fixture"
    log="$base/$mode.log"
    gui=0
    if ! timeout -k 5 75 bwrap --die-with-parent --unshare-all --new-session --cap-drop ALL \
        --ro-bind /usr /usr --ro-bind-try /var/cache/fontconfig /var/cache/fontconfig \
        --symlink usr/lib /lib --ro-bind-try /lib64 /lib64 --ro-bind /etc /etc --proc /proc --dev /dev \
        --ro-bind "$app" /app --ro-bind "$base/probe.so" /probe.so --bind "$fixture" /work \
        --bind "$fixture/storage" /var/tmp --bind "$fixture/tmp" /tmp --chdir /work/home \
        /usr/bin/env -i HOME=/work/home CASE="$mode" XDG_STATE_HOME=/work/state \
        XDG_CACHE_HOME=/work/cache XDG_CONFIG_HOME=/work/config XDG_DATA_HOME=/work/data \
        XDG_RUNTIME_DIR=/work/run TMPDIR=/work/run PATH=/usr/bin LANG=en_US.UTF-8 \
        QT_QPA_PLATFORM=offscreen QT_QUICK_BACKEND=software LD_PRELOAD=/probe.so /app \
        >"$log" 2>&1 || grep -E 'hics-fm-qml:|Ambiguous shortcut' "$log" >&2 ||
        [[ $(grep -Fxc "PASS keyboard archive $mode" "$log") != 1 ]]; then
        echo "FAIL keyboard archive $mode" >&2
        tail -30 "$log" >&2
        failed=1
        gui=1
    fi
    if ! python3 -B "$oracle" verify "$fixture"; then
        echo "FAIL archive disk oracle $mode" >&2
        failed=1
        continue
    fi
    if ((gui)); then continue; fi
    echo "PASS keyboard archive $mode and disk evidence"
done
exit "$failed"
