#!/usr/bin/env bash
set -euo pipefail
scratch=$(mktemp -d)
trap 'rm -rf -- "$scratch"' EXIT
evidence=${2:-$(mktemp -d)}
evidence=$(realpath -m "$evidence")
mkdir -p -m 700 "$evidence"
echo "AT-SPI failure directory: $evidence"
env -i HICS_AT_FAILURES="$evidence" HICS_AT_INJECT="${HICS_AT_INJECT:-}" HOME="$scratch" TMPDIR="$scratch" PATH="$PATH" XDG_RUNTIME_DIR="$scratch" GIO_USE_VFS=local LANG=C.UTF-8 dbus-run-session -- bash -ec '
    /usr/lib/at-spi2-registryd &
    registry=$!
    trap "kill $registry 2>/dev/null || true" EXIT
    python3 -B scripts/test-virtual-rows.py "$1"
    # Start a new AT-SPI client after the mouse suite. Do not retain event
    # subscriptions or cached accessible objects from closed applications.
    python3 -B scripts/test-virtual-rows.py "$1" --keys
' -- "$1"
# Trace just the app. The fixture creator touches every file before launching it.
export HICS_AT_APP="$1" HICS_AT_TRACE="$scratch/trace"
cat > "$scratch/trace-app" <<'SH'
#!/usr/bin/env bash
status=0
strace -f -qq -s 300 -o "$HICS_AT_TRACE" -e trace=write,statx,inotify_add_watch "$HICS_AT_APP" "$@" 2>"$HICS_AT_TRACE.stderr" || status=$?
cat "$HICS_AT_TRACE.stderr" >&2
exit "$status"
SH
chmod 700 "$scratch/trace-app"
HICS_FM_DISABLE_IO_URING=1 HICS_FM_TEST_LIST_BATCHES=1 QT_ACCESSIBILITY=1 \
    python3 -B scripts/gui-smoke.py --binary "$scratch/trace-app" --output "$scratch/batches.png" | tee "$scratch/batch-log"
python3 -B - "$scratch/trace" <<'PY'
from pathlib import Path
import re
import sys
trace = Path(sys.argv[1]).read_text(errors='replace')
# PR_SET_DUMPABLE=0 hides buffers from strace. Correlate ordered stderr
# records with the write lengths and require a positive metadata control.
log = Path(sys.argv[1]+".stderr").read_bytes()
records = log.splitlines(keepends=True)
writes = list(re.finditer(r'\bwrite\(2, .*?, ([0-9]+)(?:\)| <unfinished)', trace))
if records.count(b"FIRST_WINDOW_SWAP\n") != 1 or [int(m[1]) for m in writes] != list(map(len,records)):
    raise SystemExit("cannot correlate first frame and application writes")
swap = writes[records.index(b"FIRST_WINDOW_SWAP\n")]
before, after = trace[:swap.start()],trace[swap.end():]
# The policy/sidebar watches include IN_EXCL_UNLINK and IN_ONLYDIR,
# unlike Qt's watches. The folder listing also asks for IN_MODIFY.
def observers(segment):
    return sum("inotify_add_watch(" in line and "IN_EXCL_UNLINK" in line
               and "IN_ONLYDIR" in line and "IN_MODIFY" not in line
               for line in segment.splitlines())
early, late = observers(before), observers(after)
print("XDG registrations before/after swap", early, late)
if early or not late:
    raise SystemExit("XDG registration before presentation or missing control")
print("PASS first swap before XDG watches")
log = log.decode()
stat = r'statx\(\d+, [^,]+, AT_STATX_(?:FORCE|DONT)_SYNC\|AT_SYMLINK_NOFOLLOW\|AT_NO_AUTOMOUNT, STATX_ALL\|STATX_MNT_ID_UNIQUE'
early = len(re.findall(stat,before))
late = len(re.findall(stat,after))
print("listing statx before/after swap",early,late)
if early or late < 2000:
    raise SystemExit("early per-entry statx or missing positive control")
print("PASS first swap before entry statx")
ranges = re.findall(r'AT_RANGE 2 (\d+) (\d+) (\d+)',log)
if ranges != [('0','1023','1024'),('1024','2047','2048'),('2048','2304','2305')]:
    raise SystemExit(f"unexpected accessible insertion ranges: {ranges}")
print("PASS virtual insertion ranges")
PY

if [[ $# -lt 2 ]]; then rmdir "$evidence"; fi
