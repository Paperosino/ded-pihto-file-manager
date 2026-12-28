#!/usr/bin/env bash
# Executed only in the throwaway root_squash guest. Root owns the server
# files; both clients run with the unprivileged desktop identity.
set -euo pipefail
[[ -f /nfs-squash && -f /nfs-editor && $$ != 1 ]]
grep -qw 'init=/init' /proc/cmdline
base=/var/tmp/dpfm/nfs
server=/export/editor
mkdir -p "$base"/{run,config,cache,data,state,scratch} "$server/folder"
printf 'first file' > "$server/file10.txt"
printf 'second file' > "$server/file2.txt"
chmod 755 /var /var/tmp /var/tmp/dpfm /run "$server" "$server/folder"
chmod 644 "$server"/*.txt
chmod 700 "$base/run"
chown -R 65534:65534 "$base"
setfattr -n user.xdg.tags -v one,two "$server/file2.txt"
setfattr -n user.hics.comment -v old "$server/file2.txt"
setfattr -n user.hics.rating -v 1 "$server/file2.txt"
setfattr -n user.hics.fields -v '{"a":"old","b":"keep"}' "$server/file2.txt"
setfattr -n user.other -v private "$server/file2.txt"
export HOME=/mnt/editor XDG_RUNTIME_DIR="$base/run" XDG_CONFIG_HOME="$base/config"
export XDG_CACHE_HOME="$base/cache" XDG_STATE_HOME="$base/state" XDG_DATA_HOME="$base/data"
export TMPDIR="$base/scratch" QT_QPA_PLATFORM=offscreen QT_QUICK_BACKEND=software
export LANG=C.UTF-8 LANGUAGE=ru DBUS_SESSION_BUS_ADDRESS=unix:path="$base/absent"
client=(setpriv --reuid=65534 --regid=65534 --clear-groups)
check_server() {
    [[ $(getfattr --only-values -n user.xdg.tags "$server/file2.txt") == one,two ]]
    [[ $(getfattr --only-values -n user.hics.comment "$server/file2.txt") == old ]]
    [[ $(getfattr --only-values -n user.hics.rating "$server/file2.txt") == 1 ]]
    [[ $(getfattr --only-values -n user.hics.fields "$server/file2.txt") == '{"a":"old","b":"keep"}' ]]
    [[ $(getfattr --only-values -n user.other "$server/file2.txt") == private ]]
}
refuse() {
    local rc=0 reply
    reply=$(timeout 8 "${client[@]}" hics-fm-cli --meta "$HOME/file2.txt" "$@" --json) || rc=$?
    printf 'NFS_CLI %s\n' "$reply"
    [[ $rc == 3 ]]
    check_server
}
refuse tags-set '["replacement"]'
refuse comment replacement
refuse_ui() {
    local output="$base/$1.png"
    HICS_FM_SMOKE_PROPERTIES=1 HICS_FM_EXPECTED_ROWS=3 HICS_FM_SMOKE_OUTPUT="$output" \
    HICS_FM_TEST_ANNOTATION="$2" HICS_FM_TEST_GROUP="$3" HICS_FM_TEST_CHOICE="$4" \
    HICS_FM_TEST_FIRST="$5" HICS_FM_TEST_SECOND="${6:-}" HICS_FM_TEST_EXPECT_ERROR=8 \
        timeout 25 "${client[@]}" hics-fm-app --smoke-test
    test -s "$output.result.png"
    check_server
    echo "PASS: NFS Qt $2 denied, server values preserved"
}
refuse_ui editor tag-add 0 0 red
refuse_ui fields field-update 1 1 a new
refuse_ui rating rating 2 0 4
refuse_ui comment comment 3 0 new
echo 'PASS: NFS metadata CLI and Qt refused, original values preserved'
