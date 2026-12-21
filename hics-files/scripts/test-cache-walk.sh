#!/usr/bin/env bash
# Keep fixtures on disk. The only mount is in a private child namespace.
set -euo pipefail
cd "$(dirname "$0")/.."
export TMPDIR="${TMPDIR:-/var/tmp/dpfm/tmp}"
case "$(findmnt -no FSTYPE -T "$TMPDIR")" in tmpfs|ramfs|"") exit 1 ;; esac
out=$(mktemp -d "$TMPDIR/cache-walk.XXXXXXXX")
trap 'chmod u+rwx "$out/locked" 2>/dev/null || true; rm -rf -- "$out"' EXIT
bin=$(cargo build --offline --locked -p hics-fm-backend-local --example cache_walk --message-format=json |
 python3 -Bc 'import json,sys
(binary,)=[m["executable"] for m in map(json.loads,sys.stdin)
       if m.get("executable") and m["target"]["name"]=="cache_walk"]
print(binary)')
(cd "$out"; HICS_FM_MEMSTATS=1 "$bin" local "$out")
mkdir -p "$out/tree/loop"
echo item >"$out/tree/file"
(cd "$out/tree"; unshare --user --map-root-user --mount --propagation private bash -ec '
 mount --bind . loop
 exec "$1" bind "$2"
' cache-probe "$bin" "$out/tree")
