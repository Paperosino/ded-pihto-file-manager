#!/usr/bin/env bash
# No mount or test data in the host namespace.
set -euo pipefail
umask 077
cd "$(dirname "$0")/../.."
base=$(realpath -m "$1")
case "$(findmnt -no FSTYPE -T "$(dirname "$base")")" in tmpfs|ramfs|"") exit 1 ;; esac
mkdir "$base"
export TMPDIR="$base"
timeout -k 2 25 python3 -B qa/mounted-mkdir/annotation.py "${2:-${CARGO_TARGET_DIR:-target}/debug/hics-fm-app}" 9>&-
cargo build --offline --locked -p hics-fm-backend-local --example local_routes
routes=$(realpath -e "${CARGO_TARGET_DIR:-target}/debug/examples/local_routes")
timeout -k 3 30 strace -f -qq -e trace=execve,execveat -o "$base/local.exec" "$routes" 9>&-
grep -Fq "execve(\"$routes\"" "$base/local.exec"
test "$(grep -cE 'execve(at)?[(]' "$base/local.exec")" -eq 1
echo 'PASS local inspect ACL trash 100 and panel without worker exec'
cargo build --offline --locked -p hics-fm-ops --example mounted_mkdir
app=$(realpath -e "${CARGO_TARGET_DIR:-target}/debug/examples/mounted_mkdir")
export APP="$app"
cargo build --offline --locked -p hics-fm-search --example mounted_query
QUERY=$(realpath -e "${CARGO_TARGET_DIR:-target}/debug/examples/mounted_query")
export QUERY
cargo build --offline --locked -p hics-fm-ops --example mounted_annotation
timeout -k 2 20 "${CARGO_TARGET_DIR:-target}/debug/examples/mounted_annotation" 9>&-
cargo build --offline --locked -p hics-fm-backend-archive --example mounted_container
timeout -k 2 25 "${CARGO_TARGET_DIR:-target}/debug/examples/mounted_container" 9>&-
cargo build --offline --locked -p hics-fm-storage --example gio_mount_acceptance
timeout -k 5 55 "${CARGO_TARGET_DIR:-target}/debug/examples/gio_mount_acceptance" 9>&-
python3 -B scripts/test-goa.py 9>&-
cc -std=gnu11 -Wall -Wextra -Werror qa/mounted-mkdir/server.c -o "$base/server" $(pkg-config --cflags --libs fuse3)
cd "$base"
mkdir backing mount
timeout -k 5 61 unshare --user --map-current-user --keep-caps --mount --propagation private bash -eu <<'SH'
./server -f -o subtype=hics-mkdir,attr_timeout=0,entry_timeout=0,negative_timeout=0 mount >server.log 2>&1 &
daemon=$!
cleanup() {
    if mountpoint -q mount; then fusermount3 -u mount; fi
    kill "$daemon" 2>/dev/null || :
    wait "$daemon" || :
}
trap cleanup EXIT
for i in {1..100}; do
    mountpoint -q mount && break
    kill -0 "$daemon"
    sleep 0.02
done
mountpoint -q mount
setpriv --bounding-set=-all --inh-caps=-all --ambient-caps=-all "$QUERY" "$TMPDIR" 9>&-
setpriv --bounding-set=-all --inh-caps=-all --ambient-caps=-all "$APP" "$TMPDIR" 9>&-
SH
