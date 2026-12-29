#!/usr/bin/env bash
# REQ-UX-003. The smoke driver cancels a held statx and retries the same URI.
set -euo pipefail
umask 077
cd "$(dirname "$0")/../.."
app=$(realpath "$1")
base=$(realpath -m "$2")
if [[ ${3:-} == fuse ]]; then
    exec unshare --user --map-current-user --keep-caps --mount --propagation private \
        bash qa/listing-cancel/run.sh "$app" "$base" private-fuse
fi
mkdir "$base"
case "$(findmnt -no FSTYPE -T "$base")" in tmpfs|ramfs|"") exit 1 ;; esac
export TMPDIR="$base"
sha256sum -- "$app" > "$base/app.sha256"
if [[ ${3:-} == private-fuse ]]; then
    cc -std=gnu11 -Wall -Wextra -Werror qa/listing-cancel/stall.c -o "$base/stall" $(pkg-config --cflags --libs fuse3)
    launcher=(setpriv --bounding-set=-all --inh-caps=-all --ambient-caps=-all)
    modes=(1 2 5)
    preload=()
    bind=()
    cleanup_mount() {
        if mountpoint -q "$fixture/home/folder"; then
            fusermount3 -u "$fixture/home/folder" || return 1
        fi
        kill "$daemon" 2>/dev/null || :
        wait "$daemon" || :
    }
else
    cc -std=c11 -Wall -Wextra -Werror -fPIC -shared qa/listing-cancel/hold.c -o "$base/hold.so" -ldl
    g++ -std=c++20 -Wall -Wextra -Werror -fPIC -shared qa/listing-cancel/frame.cpp \
        -o "$base/frame.so" $(pkg-config --cflags --libs Qt6Quick)
    launcher=()
    modes=(1 2 3 4)
    if [[ ${3:-} == split ]]; then modes=(); fi
    modes+=(11 12 13 14 21 22 23 24)
    if [[ ${3:-} == hard ]]; then modes=(); fi
    if [[ ${3:-} != split ]]; then modes+=(6 7 8 9); fi
fi
for mode in "${modes[@]}"; do
    if [[ ${3:-} != private-fuse ]]; then
        preload=(LD_PRELOAD=/hold.so)
        bind=(--ro-bind "$base/hold.so" /hold.so)
        if ((mode >= 6)); then
            preload=(LD_PRELOAD=/hold.so:/frame.so)
            bind+=(--ro-bind "$base/frame.so" /frame.so)
        fi
    fi
    fixture="$base/$mode"
    mkdir -p "$fixture"/{home/folder,run,cache,config,data,state,storage}
    chmod 1777 "$fixture/storage"
    python3 -B scripts/view_profile.py "$fixture/config"
    printf 'second file' >"$fixture/home/file2.txt"
    printf 'tenth file' >"$fixture/home/file10.txt"
    sentinel=child.txt
    if [[ ${3:-} == private-fuse ]]; then sentinel=underlying.txt; fi
    printf unchanged >"$fixture/home/folder/$sentinel"
    if [[ ${3:-} == private-fuse ]]; then
        (cd "$fixture"; exec "$base/stall" -f -s home/folder) >"$fixture/fuse.log" 2>&1 &
        daemon=$!
        trap cleanup_mount EXIT
        for i in {1..100}; do
            mountpoint -q "$fixture/home/folder" && break
            kill -0 "$daemon"
            sleep 0.02
        done
        mountpoint -q "$fixture/home/folder"
    fi
    timeout --kill-after=3 45 "${launcher[@]}" bwrap --die-with-parent --unshare-all --new-session --ro-bind /usr /usr --ro-bind-try /var/cache/fontconfig /var/cache/fontconfig \
        --symlink usr/lib /lib --symlink usr/lib /lib64 --ro-bind /etc /etc --proc /proc --dev /dev \
        --ro-bind "$app" /app "${bind[@]}" --bind "$fixture" /work \
        --bind "$fixture/storage" /var/tmp --bind "$fixture/storage" /tmp --chdir /work/home \
        /usr/bin/env -i HOME=/work/home XDG_STATE_HOME=/work/state XDG_CACHE_HOME=/work/cache \
        XDG_CONFIG_HOME=/work/config XDG_DATA_HOME=/work/data XDG_RUNTIME_DIR=/work/run TMPDIR=/work/run \
        QT_FORCE_STDERR_LOGGING=1 PATH=/usr/bin LANG=en_US.UTF-8 QT_QPA_PLATFORM=offscreen QT_QUICK_BACKEND=software \
        HICS_FM_SMOKE_OUTPUT=/work/output.png HICS_FM_EXPECTED_ROWS=3 HICS_FM_DISABLE_IO_URING=1 \
        HICS_FM_SMOKE_LISTING_CANCEL="$mode" "${preload[@]}" /app --smoke-test 9>&- \
        >"$fixture/probe.log" 2>&1 || { tail -30 "$fixture/probe.log" >&2; exit 1; }
    for marker in blocked release released; do test -f "$fixture/$marker"; done
    if [[ ${3:-} == private-fuse ]]; then
        test -f "$fixture/retried"
        # ENG-065 runs this stage without the later UX frame audit.
        python3 -B - "$fixture" "$mode" <<'CHECK'
from pathlib import Path
import runpy
import sys

work, mode = Path(sys.argv[1]), int(sys.argv[2])
log = (work / "probe.log").read_text()
ux = runpy.run_path("qa/cancel-routes/ux.py")
ux["action_evidence"](work, "mounted-cancel", mode, log)
result = "timeout" if mode == 5 else "cancel"
if [line for line in log.splitlines() if line.startswith("PASS listing ")] != [
    f"PASS listing {result} and retry"
]:
    raise SystemExit(f"missing or contradictory mounted result for mode {mode}")
CHECK
        cleanup_mount
        trap - EXIT
    fi
    if ((mode >= 10)); then
        python3 -B qa/cancel-routes/ux.py --split-log "$fixture/probe.log"
    elif ((mode <= 5)); then
        python3 -B qa/cancel-routes/ux.py --listing-log "$fixture/probe.log"
    fi
    printf unchanged | cmp - "$fixture/home/folder/$sentinel"
    if ((mode % 10 == 5)); then
        grep -Fxq 'PASS listing timeout and retry' "$fixture/probe.log"
    elif ((mode >= 6 && mode <= 9)); then
        printf 'second file' | cmp - "$fixture/home/file2.txt"
        printf 'tenth file' | cmp - "$fixture/home/file10.txt"
        python3 -B qa/listing-cancel/hard.py "$fixture"
    elif ((mode % 10 >= 3)); then
        printf 'tenth file' | cmp - "$fixture/home/file10.txt"
        for marker in retry-armed retry-blocked retry-release retry-released; do
            test -f "$fixture/$marker"
        done
        grep -Fxq 'PASS F5 retry read after cancellation' "$fixture/probe.log"
        grep -Fxq 'PASS F5 cancel retained snapshot' "$fixture/probe.log"
    else
        grep -Fxq 'PASS listing cancel and retry' "$fixture/probe.log"
    fi
    if grep -E 'hics-fm-qml:|Ambiguous shortcut' "$fixture/probe.log" >&2; then exit 1; fi
    if [[ ${3:-} == private-fuse ]]; then
        for frame in output.png{,.loading.png,.cancelled.png}; do test -s "$fixture/$frame"; done
        if ((mode % 10 == 5)); then
            echo "PASS mounted readdir automatic timeout before release and retry"
        else
            echo "PASS mounted readdir cancel before release and retry mode $mode"
        fi
    else
        echo "PASS listing cancellation mode $mode"
    fi
done
sha256sum --check --status "$base/app.sha256"
