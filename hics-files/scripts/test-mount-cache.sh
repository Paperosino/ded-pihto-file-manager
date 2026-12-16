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
    strace -f -e openat,ppoll "$@" -o "$out/trace" "$bin" --exact mounts::mount_cache_stable_lookup_loop >"$out/result"
    grep -q '1 passed' "$out/result"
    [[ $(grep -c '"/proc/self/mountinfo"' "$out/trace") == "$expected" ]]
}
trace 1
trace 2 -e inject=ppoll:retval=1:when=5000
grep -q 'POLLPRI.*INJECTED' "$out/trace"
echo 'PASS one read over 10k lookups, one extra read after synthetic readiness'
