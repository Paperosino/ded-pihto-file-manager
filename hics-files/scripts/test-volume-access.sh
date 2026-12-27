#!/usr/bin/env bash
# Private user/mount namespace. All fixtures stay on the selected disk.
set -euo pipefail
cd "$(dirname "$0")/.."
export TMPDIR="${TMPDIR:-/var/tmp/dpfm/tmp}"
case "$(findmnt -no FSTYPE -T "$TMPDIR")" in tmpfs|ramfs|"") exit 1 ;; esac
out=$(mktemp -d "$TMPDIR/volume-access.XXXXXXXX")
trap 'rm -rf -- "$out"' EXIT
artifact(){
    cargo "$@" --offline --locked -p hics-fm-backend-local --message-format=json |
    python3 -Bc 'import json,sys
paths=[m["executable"] for m in map(json.loads,sys.stdin)
       if m.get("executable") and m["target"]["name"] in ("volume_access",)]
if len(paths)!=1: sys.exit("expected one test or example binary")
print(paths[0])'
}
bin=$(artifact build --example volume_access)
mkdir "$out/source" "$out/volume"
printf "mounted only" > "$out/source/marker"
# Cache expiry must not supply a false pass, even with custom user TTLs.
export HICS_FM_VIEW_CACHE_MIB=1 HICS_FM_TTL_SPACE=86400 HICS_FM_TTL_FILE=86400
unshare --user --map-root-user --mount --propagation private bash -ec '
 mount --bind "$1/source" "$1/volume"
 mount -o remount,bind,ro "$1/volume"
 exec "$2" "$1/volume"
' access "$out" "$bin"
