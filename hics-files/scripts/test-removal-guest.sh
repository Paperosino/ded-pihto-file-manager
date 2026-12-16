#!/usr/bin/env bash
# Exercise real kernel removal failures on an isolated ext4 guest disk.
set -euo pipefail
umask 077
cd "$(dirname "$0")/.."
base=/var/tmp/dpfm
[[ -O $base && ! -L $base && $(findmnt -n -o FSTYPE -T "$base") == btrfs ]]
exec 9>"$base/qa.lock"
flock -w 900 9
export TMPDIR=$base/tmp CARGO_TARGET_DIR=$base/target-base
work=$(mktemp -d "$base/removal.XXXXXXXX")
echo "Guest output in $work/boot.log"
trap 'rm -rf -- "$work/root" "$work/root.img" "$work/cache.img" "$work/meta.img"' EXIT
mkdir -p "$work/root"/{usr/{lib,bin},proc,dev,mnt,tmp}
# Install the exact Cargo-reported test binaries. Never pick stale hashes by glob.
install_guest_test() {
    local target=$1 binary
    shift
    binary=$(cargo test --locked --offline --no-run --message-format=json "$@" |
        python3 -c 'import json,sys
paths=[r["executable"] for r in map(json.loads,sys.stdin) if r.get("executable") and r["profile"]["test"]]
assert len(paths)==1,paths
print(paths[0])')
    strip -o "$work/root/usr/bin/$target" "$binary"
}
install_guest_test copylog -p hics-fm-ops --test copy
install_guest_test metadata -p hics-fm-backend-local --test metadata
install_guest_test trash -p hics-fm-backend-local --test trash
install_guest_test space -p hics-fm-backend-local --test copy_space
install_guest_test thumbs -p hics-fm-core --lib
cargo build --offline --locked -p hics-fm-cli
strip -o "$work/root/usr/bin/hics-fm-cli" "$CARGO_TARGET_DIR/debug/hics-fm-cli"
cargo build --offline --locked -p hics-fm-backend-local --example removal_guest
binary="$CARGO_TARGET_DIR/debug/examples/removal_guest"
touch "$work/root/removal-guest"
mkdir "$work/root"/{data,data/Trash}
chmod 755 "$work/root"/{data,data/Trash}
cd "$work"
extra=()
if [[ ${HICS_FM_TEST_META_VFAT:-0} == 1 ]]; then
    mkfs.fat -C meta.img 16384
    extra=(-drive file=meta.img,if=virtio,format=raw)
    mkdir root/vfat
    cp -L /usr/bin/insmod root/usr/bin/
    for module in fat vfat nls_cp437 nls_iso8859-1; do
        source=$(modinfo -n "$module")
        case "$source" in
            '(builtin)') ;;
            *.zst) zstd -dc "$source" >"root/$module.ko";;
            *.ko) cp "$source" "root/$module.ko";;
            *) exit 1;;
        esac
    done
fi
cp "$binary" root/usr/bin/check
strip root/usr/bin/check
for i in bash mkdir mount chmod touch setpriv chattr dd ln truncate stat sync rm; do cp -L "/usr/bin/$i" root/usr/bin/; done
for i in bin lib lib64; do ln -s "usr/${i%64}" "root/$i"; done
for i in root/usr/bin/*; do ldd "$i"; done | awk '/=> \//{print $3}' | sort -u | xargs -r cp -L -t root/usr/lib/
cp -L /lib64/ld-linux-x86-64.so.2 root/usr/lib/
chmod 755 root root/usr root/usr/bin root/usr/lib root/usr/bin/* root/usr/lib/*
cat >root/init <<'GUEST'
#!/bin/bash
export PATH=/usr/bin
mount -t proc proc /proc
trap 'echo b >/proc/sysrq-trigger' EXIT
set -ex
mount -o nodelalloc -t ext4 /dev/vdb /mnt
chmod 1777 /tmp
setpriv --reuid=1000 --regid=1000 --clear-groups /usr/bin/copylog --exact actual_copy_records_policy_distinct_inodes_bytes_and_conflict_abort --nocapture
export TMPDIR=/tmp
mkdir -p /mnt/src/nested
printf 'alpha\n' >/mnt/src/a.txt
printf 'beta\n' >/mnt/src/nested/b.txt
ln -s ../a.txt /mnt/src/nested/link
chmod 0755 /mnt
HICS_FM_TEST_TRASHLESS_MOUNT=/mnt setpriv --reuid=1000 --regid=1000 --clear-groups /usr/bin/trash a_tree_from_a_trashless_mount --nocapture
TMPDIR=/mnt /usr/bin/metadata an_absent_btime --nocapture
chmod 1777 /mnt
# Separate source and catalog. Legacy ext4 inodes have whole-second ctime.
mkdir /mnt/reuse /catalog
chmod 0700 /catalog
printf original >/mnt/reuse/oldneedle
old=$(stat -c %i /mnt/reuse/oldneedle)
lookup() { HOME=/catalog XDG_CACHE_HOME=/catalog/cache /usr/bin/hics-fm-cli --search needle --path /mnt/reuse --json; }
before=$(lookup)
[[ $before == *oldneedle* && $before == *'"indexed":true'* ]]
rm /mnt/reuse/oldneedle
printf replacement >/mnt/reuse/newneedle
[[ $(stat -c %i /mnt/reuse/newneedle) == "$old" ]]
after=$(lookup)
[[ $after == *newneedle* && $after != *oldneedle* && $after == *'"refreshed":1'* && $after == *'"partial":false'* ]]
echo "PASS guest ext4 inode reuse"
mkdir /bound
mount --bind /mnt/reuse /bound
mount_key() {
    local report
    report=$(HOME=/catalog /usr/bin/hics-fm-cli stat "$1/newneedle" --json --refresh)
    [[ $report =~ '"mnt_id":'([0-9]+) ]] || return 1
    printf '%s' "${BASH_REMATCH[1]}"
}
first=$(mount_key /mnt/reuse)
second=$(mount_key /bound)
[[ $first != "$second" && $first == "$(mount_key /mnt/reuse)" ]]
echo "PASS guest bind unique mount ids $first $second"
if [[ -d /vfat ]]; then
    for module in fat vfat nls_cp437 nls_iso8859-1; do
        if [[ -f /$module.ko ]]; then insmod "/$module.ko"; fi
    done
    mount -t vfat -o codepage=437,iocharset=iso8859-1 /dev/vdc /vfat
    both=$(HOME=/catalog /usr/bin/hics-fm-cli --probe /mnt /vfat)
    ext=${both%%$'\n'*}
    fat=${both#*$'\n'}
    [[ $fat != "$ext" && $fat == *'"cached":false'* ]]
    [[ $ext == *'"reflink":false'* && $ext == *'"xattr":true'* && $ext == *'"btime":false'* ]]
    [[ $fat == *'"xattr":false'* && $fat == *'"acl":false'* && $fat == *'"reflink":false'* ]]
    echo "PASS guest independent ext4 and FAT capabilities"
    meta() { HOME=/catalog XDG_CACHE_HOME=/catalog/cache /usr/bin/hics-fm-cli --meta "$@"; }
    for target in /vfat/item /mnt/item; do
        printf original >"$target"
        meta "$target" tag-add alpha
        meta "$target" comment note
        meta "$target" rating 4
        report=$(meta "$target")
        [[ $report == *alpha* && $report == *note* && $report == *'"rating":4'* ]]
        if [[ $target == /vfat/* ]]; then
            [[ $report == *database-only* && $report == *'"portable":false'* ]]
        else
            [[ $report == *'"storage":"xattr"'* && $report == *'"portable":true'* ]]
        fi
    done
    echo "PASS guest VFAT and ext4 metadata"
fi
touch /mnt/foreign-mode
chmod 0644 /mnt/foreign-mode
setpriv --reuid=1000 --regid=1000 --clear-groups /usr/bin/check chmod
export XDG_DATA_HOME=/data
mkdir /mnt/.Trash
chmod 1777 /mnt/.Trash
setpriv --reuid=1000 --regid=1000 --clear-groups /usr/bin/check shared
chmod 0777 /mnt/.Trash
setpriv --reuid=1000 --regid=1000 --clear-groups /usr/bin/check private
setpriv --reuid=1000 --regid=1000 --clear-groups /usr/bin/check access
/usr/bin/check immutable
/usr/bin/check busy
# Only this disposable guest volume is filled. No host directory is exported.
export HICS_FM_TEST_FULL_FS=/mnt
printf sentinel >/mnt/payload.bin
/usr/bin/space a_copy_into_a_nearly_full --nocapture
mkdir -p /mnt/thumbnails/normal
dd if=/dev/zero of=/mnt/filler bs=4096 status=none || :
sync
[[ $(stat -f -c %a /mnt) == 0 ]]
/usr/bin/thumbs a_real_full_disk --nocapture
size=$(stat -c %s /mnt/filler)
truncate -s "$((size-12288))" /mnt/filler
sync
/usr/bin/space a_copy_into_a_nearly_full --nocapture
[[ $(</mnt/payload.bin) == sentinel ]]
echo "PASS guest protected foreign payload"
/usr/bin/check readonly
GUEST
chmod +x root/init
mkfs.ext4 -q -F -d root root.img 256M
mkfs.ext4 -q -I 128 -b 4096 -m 0 -F cache.img 24M
timeout 35 qemu-system-x86_64 -accel kvm -cpu host -m 384 -smp 2 -kernel "/lib/modules/$(uname -r)/vmlinuz" \
    -drive file=root.img,if=virtio,format=raw -drive file=cache.img,if=virtio,format=raw \
    "${extra[@]}" -net none -display none -serial stdio -no-reboot -append 'root=/dev/vda rw init=/init console=ttyS0 quiet panic=1' >boot.log 2>&1
if ! grep -q '^PASS guest bind unique' boot.log || ! grep -q '^PASS guest ext4 inode reuse' boot.log || ! grep -q '^PASS guest chmod foreign owner' boot.log || ! grep -q 'observed ENOSPC after publishing' boot.log || grep -q SKIPPED boot.log || [[ $(grep -c 'test result: ok. 1 passed' boot.log) != 6 ]] ||
   ! grep -q '^PASS guest protected foreign payload' boot.log; then
    tail -50 boot.log
    exit 1
fi
grep -E 'test result:|observed ENOSPC' boot.log
for scenario in shared private access immutable busy readonly; do
    grep -q "PASS guest $scenario retained source" boot.log || { tail -25 boot.log; exit 1; }
done
if (( ${#extra[@]} )); then grep -q '^PASS guest VFAT and ext4 metadata' boot.log; fi
grep "PASS guest" boot.log
