#!/usr/bin/env bash
# REQ-KBD-131 §8.2.3. Reopen the same profile on the same mount, in a new process.
set -euo pipefail
umask 077
app=$(realpath "$1")
base=$(realpath -m "$2")
suite=${3:-restart}
case "$suite" in
    restart) cases=(move rename create trash) ;;
    rename) cases=(rename); suite=restart ;;
    conflicts) cases=(replace merge replace-folder replace-all mixed-replace mixed-merge) ;;
    mixed) cases=(mixed-replace mixed-merge); suite=conflicts ;;
    *) echo "expected restart, rename, conflicts or mixed" >&2; exit 2 ;;
esac
mkdir "$base"
export TMPDIR="$base"
g++ -shared -fPIC -o "$base/probe.so" qa/keyboard/meta-extended.cpp \
    $(pkg-config --cflags --libs Qt6Quick Qt6Test)
status=0
for mode in "${cases[@]}"; do
    fixture="$base/$mode"
    mkdir -p "$fixture"/{home,dest,run,cache,config,data,state,storage}
    chmod 1777 "$fixture/storage"
    python3 -B scripts/view_profile.py "$fixture/config"
    inode=$(python3 -B qa/keyboard/meta-extended.py prepare "$mode" "$fixture")
    log="$base/$mode.log"
    if timeout 100 bwrap --die-with-parent --unshare-all --new-session --cap-drop ALL \
        --ro-bind /usr /usr --ro-bind-try /var/cache/fontconfig /var/cache/fontconfig \
        --symlink usr/lib /lib --symlink usr/lib /lib64 --ro-bind /etc /etc --proc /proc --dev /dev \
        --ro-bind "$app" /app --ro-bind "$base/probe.so" /probe.so \
        --ro-bind "$PWD/qa/keyboard/meta-extended.py" /oracle.py --bind "$fixture" /work \
        --bind "$fixture/storage" /var/tmp --bind "$fixture/storage" /tmp --chdir /work/home \
        /usr/bin/env -i HOME=/work/home CASE="$mode" INODE="$inode" SUITE="$suite" \
        XDG_STATE_HOME=/work/state XDG_CACHE_HOME=/work/cache XDG_CONFIG_HOME=/work/config \
        XDG_DATA_HOME=/work/data XDG_RUNTIME_DIR=/work/run TMPDIR=/work/run PATH=/usr/bin \
        LANG=en_US.UTF-8 QT_QPA_PLATFORM=offscreen QT_QUICK_BACKEND=software \
        /usr/bin/bash -euc '
            STAGE=apply LD_PRELOAD=/probe.so /app
            python3 -B /oracle.py apply "$CASE" /work "$INODE"
            if [[ $SUITE == restart ]]; then
                STAGE=undo LD_PRELOAD=/probe.so /app
                python3 -B /oracle.py undo "$CASE" /work "$INODE"
            fi
        ' >"$log" 2>&1; then
        if ! grep -Fxq "PASS keyboard stage $mode apply" "$log" ||
            { [[ $suite == restart ]] && ! grep -Fxq "PASS keyboard stage $mode undo" "$log"; } ||
            grep -E 'hics-fm-qml:|Ambiguous shortcut' "$log" >&2; then
            echo "Invalid keyboard evidence: $mode" >&2
            status=1
            continue
        fi
        echo "PASS keyboard $suite $mode and disk evidence"
    else
        code=$?
        tail -15 "$log" >&2
        if [[ $suite == conflicts && $code == 77 ]] && grep -q '^BLOCKED keyboard conflict:' "$log" &&
            ! grep -E 'hics-fm-qml:|Ambiguous shortcut' "$log" >&2 &&
            python3 -B qa/keyboard/meta-extended.py blocked "$mode" "$fixture" "$inode"; then
            if [[ $status == 0 ]]; then status=77; fi
        else
            status=1
        fi
    fi
done
exit "$status"
