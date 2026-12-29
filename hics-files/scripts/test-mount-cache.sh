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
    local -a test=("$bin" --exact mounts::tests::mount_cache_stable_lookup_loop)
    local marker='test mounts::tests::mount_cache_stable_lookup_loop ... ok'
    if [[ ${1:-} == watch ]]; then
        shift
        test=("$volume" denied)
        marker='PASS stable 10000'
    fi
    strace -f -ttt -s 256 -e open,openat,openat2,inotify_add_watch,ppoll,listmount,unshare,fchdir "$@" -o "$out/trace" "${test[@]}" >"$out/result"
    grep -Fxq "$marker" "$out/result"
    if [[ $marker == test* ]]; then
        grep -Fq 'test result: ok. 1 passed; 0 failed; 0 ignored;' "$out/result"
    else
        grep -q 'listmount(.*ENOSYS.*INJECTED' "$out/trace"
        grep -q 'ppoll(.*POLLPRI' "$out/trace"
    fi
    python3 -B - "$out/trace" "$expected" <<'PYTHON'
from decimal import Decimal
from pathlib import Path
import re
import sys

events = Path(sys.argv[1]).read_text().splitlines()
reads = []
task = None
monitor = False
for line in events:
    if re.search(r'open(?:at2?)?\([^"]*"(?:[^"]*/)?(?:mountinfo|mounts)"', line):
        if not re.search(r'openat2\(\d+, "(?:mountinfo|mounts)"', line):
            raise SystemExit("mount table opened without a task dirfd")
    call = re.search(r'(\d+\.\d+) openat2\((\d+), "(self|mounts|mountinfo)", (.*)\)\s+= (\d+)$', line)
    if not call:
        continue
    stamp, parent, name, flags, fd = call.groups()
    required = {"RESOLVE_NO_XDEV", "RESOLVE_NO_MAGICLINKS", "RESOLVE_BENEATH", "O_CLOEXEC"}
    if name == "self":
        required.update(("O_PATH", "O_DIRECTORY"))
        assert task is None, "unfinished mount snapshot"
        task = fd
    else:
        required.update(("RESOLVE_NO_SYMLINKS", "O_NOFOLLOW"))
        assert task == parent, "mount files did not share the verified proc directory"
        if name == "mounts":
            assert not monitor, "duplicate monitor"
            monitor = True
        else:
            assert monitor, "table read before arming the monitor"
            reads.append(Decimal(stamp))
            task, monitor = None, False
    if not required.issubset(re.findall(r'\b[A-Z_]+\b', flags)):
        raise SystemExit("missing openat2 protection for " + name)
assert task is None, "unfinished mount snapshot"
assert len(reads) == int(sys.argv[2]), (sys.argv[2], reads)
for first, second in zip(reads, reads[1:]):
    assert second - first >= Decimal(1), ("mountinfo reread too soon", reads)
print("PASS mountinfo reads", len(reads), "intervals", [str(b-a) for a,b in zip(reads, reads[1:])])
PYTHON
}
trace 1
# retval alone does not populate revents. strace writes from the start of
# arg1, so preserve the first pollfd and verify its fd on every injection.
ready=$(python3 -B - "$out/trace" <<'PYTHON'
import re
import select
import struct
import sys

with open(sys.argv[1]) as log:
    for line in log:
        event = re.search(r"ppoll\(\[\{fd=(\d+), events=POLLPRI\}", line)
        if event:
            fd = int(event[1])
            print(struct.pack("@ihh", fd, select.POLLPRI, select.POLLPRI).hex())
            break
    else:
        sys.exit("missing mount monitor pollfd")
PYTHON
)
# Only the backend installs a watch provider. Force its procfs reader too.
volume=${2:-}
if [[ -z "$volume" ]]; then
    volume=$(cargo build --offline --locked -p hics-fm-backend-local --example volume_check --message-format=json |
        python3 -Bc 'import json,sys
paths = [m["executable"] for m in map(json.loads,sys.stdin)
         if m.get("executable") and m["target"]["name"] == "volume_check"]
if len(paths) != 1: sys.exit("expected one volume_check example")
print(paths[0])')
fi
trace 1 watch -e inject=listmount:error=ENOSYS -e inject=inotify_add_watch:error=ENOSPC:when=1
grep -q 'inotify_add_watch(.*"mountinfo".*ENOSPC.*INJECTED' "$out/trace"
trace 1 watch -e inject=listmount:error=ENOSYS -e inject=unshare:error=EPERM:when=1
grep -q 'unshare(CLONE_FS).*EPERM.*INJECTED' "$out/trace"
if grep -Eq 'fchdir\(|inotify_add_watch\(' "$out/trace"; then exit 1; fi
# Change between reading and publishing, then two invalidations during lookup.
trace 4 -e "inject=ppoll:retval=1:poke_exit=@arg1=$ready:when=1..9000+4000"
[[ $(grep -c 'ppoll(.*INJECTED' "$out/trace") == 3 ]]
[[ $(grep -Ec 'ppoll\(\[\{fd=([0-9]+), events=POLLPRI\}.* = 1 \(\[\{fd=\1, revents=POLLPRI\}.*INJECTED' "$out/trace") == 3 ]]
echo 'PASS one read over 10k stable lookups and rate-limited reloads after synthetic readiness'
