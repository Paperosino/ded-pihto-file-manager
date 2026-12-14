#!/usr/bin/env bash
# Private bus and fixture only. Never mount or inspect a location on the desktop bus.
set -euo pipefail
umask 077
cd "$(dirname "$0")/.."
base=/var/tmp/dpfm
[[ -O "$base" && ! -L "$base" && $(findmnt -n -o FSTYPE -T "$base") != tmpfs ]]
export CARGO_TARGET_DIR="$base/target-base" TMPDIR="$base/tmp"
exec 9>"$base/qa.lock"
flock -w 400 9
cli="$CARGO_TARGET_DIR/debug/hics-fm-cli"
cargo build --offline --locked -p hics-fm-cli --no-default-features
if "$cli" --help | grep -q 'gvfs mounts'; then exit 1; fi
cargo build --offline --locked -p hics-fm-cli --features gvfs
cargo test --offline --locked -p hics-fm-backend-gvfs
deps=$(cargo tree --locked --offline -p hics-fm-backend-gvfs)
if grep -Eq '(gio|glib)-sys' <<<"$deps"; then exit 1; fi
linked=$(ldd "$cli")
if grep -Eq 'lib(gio|glib)-2.0' <<<"$linked"; then exit 1; fi
home=$(mktemp -d "$base/gvfs.XXXXXXXX")
trap 'rm -rf -- "$home"' EXIT
export HOME=$home XDG_RUNTIME_DIR=$home XDG_DATA_HOME=$home/data XDG_CONFIG_HOME=$home/config XDG_CACHE_HOME=$home/cache
unset DBUS_SESSION_BUS_ADDRESS
log=$home/provider.log
if ! timeout 50 dbus-run-session -- python3 -B scripts/test-gvfs.py "$cli" >"$log" 2>&1; then
    tail -30 "$log" >&2
    exit 1
fi
# gvfsd-localtest records each separate metadata request. Both enumerations
# together must leave only the explicit stat of the known fixture file.
grep -a '^PASS' "$log"
[[ $(grep -ac 'try_query_info (filename =' "$log") == 1 ]]
grep -aFq "try_query_info (filename = $home/listing/0)" "$log"
echo 'PASS no per-entry QueryInfo during enumeration'
