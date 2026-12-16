#!/usr/bin/env bash
# Observe real descriptor-relative claims in a process-private XDG trash.
set -euo pipefail
cd "$(dirname "$0")/.."
export TMPDIR="${TMPDIR:-/var/tmp/dpfm/tmp}"
mkdir -p "$TMPDIR"
case "$(findmnt -n -o FSTYPE -T "$TMPDIR")" in tmpfs|ramfs) echo "Disk-backed TMPDIR required" >&2; exit 1 ;; esac
work=$(mktemp -d "$TMPDIR/trash-claims.XXXXXXXX")
trap 'rm -rf -- "$work"' EXIT
bin=$(cargo test --locked --offline -p hics-fm-backend-local --test trash_no_clobber --no-run --message-format=json |
    python3 -Bc 'import json,sys
binary, = [m["executable"] for m in map(json.loads,sys.stdin)
           if m.get("executable") and m["target"]["name"] == "trash_no_clobber"]
print(binary)')
strace -f -s 512 -e trace=%file -o "$work/trace" "$bin" --exact \
    dangling_info_and_object_reserve_distinct_names_without_following_links >"$work/result"
grep -q '1 passed' "$work/result"
python3 -B - "$work/trace" <<'PY'
from pathlib import Path
import re,sys
trace = Path(sys.argv[1]).read_text()
# A stale .trashinfo wins O_EXCL, a dangling payload skips the next candidate.
claims = re.findall(r'openat\(\d+, "(collision(?:\.\d+)?\.txt\.trashinfo)", ([^\n]+)', trace)
created = [(name, flags) for name, flags in claims if "O_CREAT" in flags]
assert [name for name, _ in created] == ["collision.txt.trashinfo", "collision.2.txt.trashinfo"], created
assert all("O_NOFOLLOW" in flags and "O_EXCL" in flags for _, flags in created), created
assert "EEXIST" in created[0][1], created
assert "collision.3.txt" not in trace and "seed.1.txt" not in trace, "eagerly probing unused names"
print("PASS lazy descriptor-relative trash claims and both dangling collisions")
PY
