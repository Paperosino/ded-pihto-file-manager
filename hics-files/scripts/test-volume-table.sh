#!/usr/bin/env bash
# Private user/mount namespace. All fixtures stay on the selected disk.
set -euo pipefail
cd "$(dirname "$0")/.."
export TMPDIR="${TMPDIR:-/var/tmp/dpfm/tmp}"
case "$(findmnt -no FSTYPE -T "$TMPDIR")" in tmpfs|ramfs|"") exit 1 ;; esac
out=$(mktemp -d "$TMPDIR/volume-check.XXXXXXXX")
trap 'rm -rf -- "$out"' EXIT
artifact(){
    cargo "$@" --offline --locked -p hics-fm-backend-local --message-format=json |
    python3 -Bc 'import json,sys
paths=[m["executable"] for m in map(json.loads,sys.stdin)
       if m.get("executable") and m["target"]["name"] in ("listing","volume_check")]
if len(paths)!=1: sys.exit("expected one test or example binary")
print(paths[0])'
}
bin=$(artifact build --example volume_check)
testbin=$(artifact test --test listing --no-run)
trace(){
    local mode=$1
    shift
    strace -o "$out/$mode" -e trace=listmount,statmount,openat,inotify_add_watch "$@" "$bin" "$mode" >"$out/result"
    grep -q '^PASS ' "$out/result"
}
trace native
trace denied -e inject=listmount:error=ENOSYS
trace partial -e inject=statmount:error=EOPNOTSUPP:when=2
trace burst
python3 -B - "$out" <<'PY'
import sys
from pathlib import Path
for name, enumerations, fallback in [('native',1,0),('denied',1,1),('partial',1,1),('burst',2,0)]:
    lines=(Path(sys.argv[1])/name).read_text().splitlines()
    def count(prefix):
        return sum(line.startswith(prefix) for line in lines)
    if count('listmount(')!=enumerations or count('openat(AT_FDCWD, "/proc/self/mountinfo"')!=fallback:
        sys.exit(f'{name} unexpected snapshot count')
    if name=='native' and (not count('statmount(') or not any(
            x.startswith('inotify_add_watch(') and '"/proc/self/mountinfo"' in x and ' = -1' not in x for x in lines)):
        sys.exit('missing native enumeration or mountinfo watch')
print('PASS native 10000 and atomic fallback')
print('PASS burst 100')
PY
mkdir "$out/source" "$out/target space"
(cd "$out"; unshare --user --map-root-user --mount --propagation private "$bin" bind)
"$testbin" --exact broken_target_is_a_flag >"$out/links"
grep -q '1 passed' "$out/links"
echo 'PASS dangling and cyclic links'
HICS_FM_DISABLE_IO_URING=1 strace -f -e statx -o "$out/stat" "$testbin" --exact maintenance_stat_policy >"$out/walk"
grep -q '1 passed' "$out/walk"
grep '"scan-leaf"' "$out/stat" | grep -q AT_STATX_DONT_SYNC
if grep -E '"scan-(leaf|child)"' "$out/stat" |grep -v AT_STATX_DONT_SYNC; then exit 1;fi
echo 'PASS cached background walk'
