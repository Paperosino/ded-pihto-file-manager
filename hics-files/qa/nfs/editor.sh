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
setfattr -n user.other -v private "$server/file2.txt"
export HOME=/mnt/editor XDG_RUNTIME_DIR="$base/run" XDG_CONFIG_HOME="$base/config"
export XDG_CACHE_HOME="$base/cache" XDG_STATE_HOME="$base/state" XDG_DATA_HOME="$base/data"
export TMPDIR="$base/scratch" QT_QPA_PLATFORM=offscreen QT_QUICK_BACKEND=software
export LANG=C.UTF-8 LANGUAGE=ru DBUS_SESSION_BUS_ADDRESS=unix:path="$base/absent"
client=(setpriv --reuid=65534 --regid=65534 --clear-groups)
check_server() {
    [[ $(getfattr --only-values -n user.xdg.tags "$server/file2.txt") == one,two ]]
    [[ $(getfattr --only-values -n user.hics.comment "$server/file2.txt") == old ]]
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
export HICS_FM_SMOKE_PROPERTIES=1 HICS_FM_EXPECTED_ROWS=3 HICS_FM_SMOKE_OUTPUT="$base/editor.png"
export HICS_FM_TEST_ANNOTATION=tag-add HICS_FM_TEST_GROUP=0 HICS_FM_TEST_CHOICE=0
export HICS_FM_TEST_FIRST=red HICS_FM_TEST_SECOND='' HICS_FM_TEST_EXPECT_ERROR=8
timeout 25 "${client[@]}" hics-fm-app --smoke-test
test -s "$base/editor.png.result.png"
check_server
echo 'PASS: NFS metadata CLI and Qt refused, original values preserved'
