#!/usr/bin/env bash
# REQ-UX-003. The smoke driver cancels a held statx and retries the same URI.
set -euo pipefail
umask 077
cd "$(dirname "$0")/../.."
app=$(realpath "$1")
base=$(realpath -m "$2")
mkdir "$base"
case "$(findmnt -no FSTYPE -T "$base")" in tmpfs|ramfs|"") exit 1 ;; esac
export TMPDIR="$base"
cc -std=c11 -Wall -Wextra -Werror -fPIC -shared qa/listing-cancel/hold.c -o "$base/hold.so" -ldl
for mode in 1 2 3 4; do
    fixture="$base/$mode"
    mkdir -p "$fixture"/{home/folder,run,cache,config,data,state,storage}
    chmod 1777 "$fixture/storage"
    python3 -B scripts/view_profile.py "$fixture/config"
    printf 'second file' >"$fixture/home/file2.txt"
    printf 'tenth file' >"$fixture/home/file10.txt"
    printf 'unchanged' >"$fixture/home/folder/child.txt"
    timeout --kill-after=3 45 bwrap --die-with-parent --unshare-all --new-session --ro-bind /usr /usr --ro-bind-try /var/cache/fontconfig /var/cache/fontconfig \
        --symlink usr/lib /lib --symlink usr/lib /lib64 --ro-bind /etc /etc --proc /proc --dev /dev \
        --ro-bind "$app" /app --ro-bind "$base/hold.so" /hold.so --bind "$fixture" /work \
        --bind "$fixture/storage" /var/tmp --bind "$fixture/storage" /tmp --chdir /work/home \
        /usr/bin/env -i HOME=/work/home XDG_STATE_HOME=/work/state XDG_CACHE_HOME=/work/cache \
        XDG_CONFIG_HOME=/work/config XDG_DATA_HOME=/work/data XDG_RUNTIME_DIR=/work/run TMPDIR=/work/run \
        QT_FORCE_STDERR_LOGGING=1 PATH=/usr/bin LANG=en_US.UTF-8 QT_QPA_PLATFORM=offscreen QT_QUICK_BACKEND=software \
        HICS_FM_SMOKE_OUTPUT=/work/output.png HICS_FM_EXPECTED_ROWS=3 HICS_FM_DISABLE_IO_URING=1 \
        HICS_FM_SMOKE_LISTING_CANCEL="$mode" LD_PRELOAD=/hold.so /app --smoke-test \
        >"$fixture/probe.log" 2>&1 || { tail -30 "$fixture/probe.log" >&2; exit 1; }
    for marker in blocked release released; do test -f "$fixture/$marker"; done
    printf unchanged | cmp - "$fixture/home/folder/child.txt"
    if ((mode >= 3)); then
        printf 'tenth file' | cmp - "$fixture/home/file10.txt"
        grep -Fxq 'PASS F5 cancel retained snapshot' "$fixture/probe.log"
    else
        grep -Fxq 'PASS listing cancel and retry' "$fixture/probe.log"
    fi
    if grep -E 'hics-fm-qml:|Ambiguous shortcut' "$fixture/probe.log" >&2; then exit 1; fi
    echo "PASS listing cancellation mode $mode"
done
