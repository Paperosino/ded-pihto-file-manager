#!/usr/bin/env bash
# Run on a stable mount namespace, without modifying mounts or requiring root.
set -euo pipefail
cd "$(dirname "$0")/.."
export TMPDIR="${TMPDIR:-/var/tmp/dpfm/tmp}"
mkdir -p "$TMPDIR"
case "$(findmnt -n -o FSTYPE -T "$TMPDIR")" in
    tmpfs|ramfs) echo "Disk-backed TMPDIR required" >&2; exit 1 ;;
esac
out=$(mktemp -d "$TMPDIR/mount-cache.XXXXXXXX")
trap 'rm -rf -- "$out"' EXIT
bin=${1:-}
if [[ -z "$bin" ]]; then
    bin=$(cargo test --offline --locked -p hics-fm-vfs --lib --no-run --message-format=json |
        python3 -Bc 'import json,sys
paths = [m["executable"] for m in map(json.loads,sys.stdin)
         if m.get("executable") and m["target"]["name"] == "hics_fm_vfs"]
if len(paths) != 1: sys.exit("expected one VFS unit binary")
print(paths[0])')
fi
trace() {
    local expected=$1
    shift
    strace -f -ttt -e openat,ppoll "$@" -o "$out/trace" "$bin" --exact mounts::tests::mount_cache_stable_lookup_loop >"$out/result"
    grep -q '1 passed' "$out/result"
    python3 -B - "$out/trace" "$expected" <<'PYTHON'
from decimal import Decimal
from pathlib import Path
import re
import sys

events = Path(sys.argv[1]).read_text().splitlines()
reads = [Decimal(match[1]) for line in events
         if (match := re.search(r'(\d+\.\d+) openat\([^,]+, "/proc/self/mountinfo"', line))]
assert len(reads) == int(sys.argv[2]), (sys.argv[2], reads)
for first, second in zip(reads, reads[1:]):
    assert second - first >= Decimal(1), ("mountinfo reread too soon", reads)
print("PASS mountinfo reads", len(reads), "intervals", [str(b-a) for a,b in zip(reads, reads[1:])])
PYTHON
}
trace 1
# Change between reading and publishing, then two invalidations during lookup.
trace 4 -e inject=ppoll:retval=1:when=1..9000+4000
grep -q 'POLLPRI.*INJECTED' "$out/trace"
echo 'PASS one read over 10k stable lookups and rate-limited reloads after synthetic readiness'
