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
    strace -f -qq -o "$out/$mode" -e trace=listmount,statmount,open,openat,openat2,unshare,fchdir,inotify_add_watch "$@" "$bin" "$mode" >"$out/result"
    grep -q '^PASS ' "$out/result"
}
trace native
trace denied -e inject=listmount:error=ENOSYS
trace partial -e inject=statmount:error=EOPNOTSUPP:when=2
trace burst
python3 -B - "$out" <<'PY'
import re
import sys
from pathlib import Path
for name, enumerations, fallback in [('native',1,0),('denied',1,1),('partial',1,1),('burst',2,0)]:
    lines=(Path(sys.argv[1])/name).read_text().splitlines()
    task = owner = worker = None
    armed = False
    private = set()
    watches = reads = native = stats = 0
    for raw in lines:
        tid, call = raw.split(maxsplit=1)
        if re.search(r'(?:open(?:at2?)?|inotify_add_watch)\([^"]*"/[^"]*/mountinfo"', call):
            sys.exit(f'{name} absolute mountinfo lookup')
        pin = re.fullmatch(r'openat2\(\d+, "self", (.*)\)\s+= (\d+)', call)
        if pin:
            task, owner, worker = pin[2], tid, None
            armed = False
            if not all(flag in pin[1] for flag in ('O_PATH', 'O_DIRECTORY', 'RESOLVE_BENEATH',
                                                  'RESOLVE_NO_XDEV', 'RESOLVE_NO_MAGICLINKS')):
                sys.exit(f'{name} insufficient proc task flags')
        if task and tid == owner and re.fullmatch(rf'openat2\({task}, "mounts", .*\)\s+= \d+', call):
            armed = True
        if re.fullmatch(r'unshare\(CLONE_FS\)\s+= 0', call):
            private.add(tid)
        if armed and tid != owner and tid in private and re.fullmatch(rf'fchdir\({task}\)\s+= 0', call):
            worker = tid
        if call.startswith('inotify_add_watch('):
            if worker != tid or not re.fullmatch(r'inotify_add_watch\(\d+, "mountinfo", .*\)\s+= \d+', call):
                sys.exit(f'{name} unanchored or failed watch')
            if not all(flag in call for flag in ('IN_MODIFY','IN_ATTRIB','IN_DONT_FOLLOW')):
                sys.exit(f'{name} wrong watch mask')
            watches += 1
            private.remove(tid)
            worker = None
        if call.startswith('listmount('):
            native += 1
            if watches != native:
                sys.exit(f'{name} unarmed enumeration')
        stats += call.startswith('statmount(')
        if re.search(r'open(?:at2?)?\([^"]*"mountinfo"', call):
            if (not re.fullmatch(rf'openat2\({task}, "mountinfo", .*\)\s+= \d+', call)
                    or not all(flag in call for flag in ('O_NOFOLLOW','RESOLVE_NO_XDEV',
                               'RESOLVE_NO_SYMLINKS','RESOLVE_NO_MAGICLINKS','RESOLVE_BENEATH'))):
                sys.exit(f'{name} unanchored fallback')
            reads += 1
    if native != enumerations or watches != enumerations or reads != fallback:
        sys.exit(f'{name} unexpected snapshots {native}, watches {watches}, reads {reads}')
    if name == 'native' and not stats:
        sys.exit('missing statmount')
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
