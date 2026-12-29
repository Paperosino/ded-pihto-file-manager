#!/usr/bin/env bash
# REQ-UX-003. Cancel after one real unlinkat pair, before the next purge request.
set -euo pipefail
umask 077
cd "$(dirname "$0")/../.."
app=$(realpath "$1")
base=$(realpath -m "$2")
mkdir "$base"
case "$(findmnt -no FSTYPE -T "$base")" in tmpfs|ramfs|"") exit 1 ;; esac
export TMPDIR="$base"
sha256sum -- "$app" > "$base/app.sha256"
cc -std=c11 -Wall -Wextra -Werror -fPIC -shared qa/trash-cancel/hold.c -o "$base/hold.so" -ldl
for mode in 1 2; do
    fixture="$base/$mode"
    mkdir -p "$fixture"/{home/folder,run,cache,config,data,state,storage}
    chmod 1777 "$fixture/storage"
    python3 -B scripts/view_profile.py "$fixture/config"
    mkdir -m700 -p "$fixture/data/Trash"/{files,info}
    for i in 1 2 3; do
        printf 'payload %d' "$i" >"$fixture/data/Trash/files/probe-$i"
        printf '[Trash Info]\nPath=/work/home/probe-%d\nDeletionDate=2025-01-01T00:00:00\n' "$i" \
            >"$fixture/data/Trash/info/probe-$i.trashinfo"
    done
    timeout --kill-after=3 45 bwrap --die-with-parent --unshare-all --new-session --ro-bind /usr /usr --ro-bind-try /var/cache/fontconfig /var/cache/fontconfig \
        --symlink usr/lib /lib --symlink usr/lib /lib64 --ro-bind /etc /etc --proc /proc --dev /dev \
        --ro-bind "$app" /app --ro-bind "$base/hold.so" /hold.so --bind "$fixture" /work \
        --bind "$fixture/storage" /var/tmp --bind "$fixture/storage" /tmp --chdir /work/home \
        /usr/bin/env -i HOME=/work/home XDG_STATE_HOME=/work/state XDG_CACHE_HOME=/work/cache \
        XDG_CONFIG_HOME=/work/config XDG_DATA_HOME=/work/data XDG_RUNTIME_DIR=/work/run TMPDIR=/work/run \
        QT_FORCE_STDERR_LOGGING=1 PATH=/usr/bin LANG=en_US.UTF-8 QT_QPA_PLATFORM=offscreen QT_QUICK_BACKEND=software \
        HICS_FM_SMOKE_OUTPUT=/work/output.png HICS_FM_EXPECTED_ROWS=1 HICS_FM_DISABLE_IO_URING=1 \
        HICS_FM_SMOKE_PURGE_CANCEL="$mode" LD_PRELOAD=/hold.so /app --smoke-test \
        >"$fixture/probe.log" 2>&1 || { tail -30 "$fixture/probe.log" >&2; exit 1; }
    for marker in blocked release released; do test -f "$fixture/$marker"; done
    python3 -B - "$fixture/data/Trash" <<'PYTHON'
import sys
from pathlib import Path
root = Path(sys.argv[1])
files = {p.name for p in (root/'files').iterdir()}
assert len(files) == 2 and files <= {'probe-1','probe-2','probe-3'}, files
assert {p.name for p in (root/'info').iterdir()} == {n+'.trashinfo' for n in files}
for n in files:
    assert (root/'files'/n).read_bytes() == ('payload ' + n[-1]).encode()
    assert (root/'info'/(n+'.trashinfo')).read_text() == (
        f'[Trash Info]\nPath=/work/home/{n}\nDeletionDate=2025-01-01T00:00:00\n')
PYTHON
    grep -Fxq 'PASS purge cancel after first pair' "$fixture/probe.log"
    if grep -E 'hics-fm-qml:|Ambiguous shortcut' "$fixture/probe.log" >&2; then exit 1; fi
    echo "PASS purge cancellation mode $mode"
done
sha256sum --check --status "$base/app.sha256"
