#!/usr/bin/env bash
# Boot only disposable disks. The integrator supplies both exact Cargo test binaries.
set -euo pipefail
umask 077
if (( $# != 2 )); then
    echo "Usage: $0 /absolute/path/to/copy_mounts_native-<hash> copy_mixed_window-<hash>" >&2
    exit 2
fi
for test_bin in "$@"; do
    [[ -f $test_bin && -x $test_bin && -O $test_bin && ! -L $test_bin ]] || exit 2
done
ops=$(realpath -e -- "$2")
[[ $ops =~ ^/.*/copy_mixed_window-[[:xdigit:]]+$ ]] || exit 2
binary=$(realpath -e -- "$1")
[[ $binary =~ ^/.*/copy_mounts_native-[[:xdigit:]]+$ ]] || exit 2
cd "$(dirname "$0")/.."
source scripts/network-guest-release.sh
release=$(network_guest_release)
base=/var/tmp/dpfm
[[ $EUID != 0 && ${TMPDIR:-} == "$base/tmp" && -O $base && -O $TMPDIR &&
   $(realpath -e "$TMPDIR") == "$TMPDIR" && $(findmnt -no FSTYPE -T "$TMPDIR") == btrfs &&
   -r /dev/kvm && -w /dev/kvm && ! -L $base/qa.lock ]]
for tool in debugfs mkfs.ext4 mkfs.fat mkntfs ntfscp ntfscat mcopy modinfo zstd strip ldd qemu-system-x86_64 timeout; do
    command -v "$tool" >/dev/null || { echo "Missing $tool" >&2; exit 1; }
done
if [[ ! /proc/self/fd/9 -ef "$base/qa.lock" ]]; then
    exec 9>>"$base/qa.lock"
fi
flock -n 9 || { echo "qa.lock busy" >&2; exit 1; }
work=$(mktemp -d "$TMPDIR/copy-mounts.XXXXXXXX")
trap 'rm -rf -- "$work"' EXIT
cd "$work"
mkdir -p root/{usr/{bin,lib},proc,dev,sys,work,fat,ntfs,run,etc}
for i in bin lib lib64; do ln -s "usr/${i%64}" "root/$i"; done
strip -o root/usr/bin/native "$binary"
strip -o root/usr/bin/ops "$ops"
for tool in bash chmod sync mount insmod setpriv umount; do
    install -m 755 "/usr/bin/$tool" "root/usr/bin/$tool"
done
for exe in root/usr/bin/*; do LC_ALL=C ldd "$exe"; done >libraries
if grep -q 'not found' libraries; then cat libraries >&2; exit 1; fi
awk '/=> \// {print $3}' libraries | sort -u | xargs -r cp -L -t root/usr/lib/
cp -L /lib64/ld-linux-x86-64.so.2 root/usr/lib/
chmod 755 root root/usr root/usr/{bin,lib} root/usr/{bin,lib}/* root/{proc,dev,sys,fat,ntfs}
for module in nls_cp437 nls_iso8859-1 nls_utf8 fat vfat ntfs3; do
    path=$(modinfo -k "$release" -n "$module")
    case "$path" in
        '(builtin)') continue ;;
        *.ko.zst) zstd -dc "$path" >"root/$module.ko" ;;
        *.ko) cp "$path" "root/$module.ko" ;;
        *) echo "Unsupported module $path" >&2; exit 1 ;;
    esac
done
cat >root/init <<'GUEST'
#!/bin/bash
set -euo pipefail
export PATH=/usr/bin
mount -t proc proc /proc
trap 'echo b >/proc/sysrq-trigger' EXIT
mount -t sysfs sysfs /sys
# The serial FIFO can still contain the last test lines at SysRq reset.
# Keep the entire report on the disposable root, including the final marker.
exec >/report 2>&1
echo "Guest kernel $(</proc/sys/kernel/osrelease)"
for module in nls_cp437 nls_iso8859-1 nls_utf8 fat vfat ntfs3; do
    if [[ -f /$module.ko ]]; then insmod "/$module.ko"; fi
done
mount -t ext4 /dev/vdb /work
chmod 1777 /work
mount -t vfat -o ro,codepage=437,iocharset=iso8859-1,umask=022 /dev/vdc /fat
mount -t ntfs3 -o ro,iocharset=utf8,umask=022 /dev/vdd /ntfs
export TMPDIR=/work HOME=/work HICS_FM_COPY_MOUNTS_GUEST=1
export HICS_FM_FAT_SAMPLE=/fat/sample HICS_FM_NTFS_SAMPLE=/ntfs/sample
setpriv --reuid=1000 --regid=1000 --clear-groups --no-new-privs /usr/bin/native \
    --exact native_sources_decline_before_local_prefix_and_resume_per_file \
    --test-threads=1 --show-output
setpriv --reuid=1000 --regid=1000 --clear-groups --no-new-privs /usr/bin/ops \
    --exact mixed_mounts_fall_back_to_individual_source_observations \
    --test-threads=1 --show-output
umount /ntfs
umount /fat
umount /work
echo 'PASS copy_mounts_native ext4 vfat ntfs3'
sync
GUEST
chmod 755 root/init
mkfs.ext4 -q -F -d root root.img 384M
mkfs.ext4 -q -F work.img 128M
printf '%4096s' '' | tr ' ' Z >sample
mkfs.fat -C fat.img 32768
mcopy -i fat.img sample ::/sample
mcopy -i fat.img ::/sample - | cmp sample -
truncate -s 64M ntfs.img
mkntfs -F -Q ntfs.img
ntfscp ntfs.img sample /sample
ntfscat ntfs.img /sample | cmp sample -
echo "Testing $binary and $ops with $release"
if ! timeout -k 5 90 qemu-system-x86_64 -accel kvm -cpu host -m 512 -smp 2 \
    -kernel "/lib/modules/$release/vmlinuz" -no-user-config -nodefaults -nic none \
    -drive file=root.img,if=virtio,format=raw -drive file=work.img,if=virtio,format=raw \
    -drive file=fat.img,if=virtio,format=raw,readonly=on -drive file=ntfs.img,if=virtio,format=raw,readonly=on \
    -display none -monitor none -serial stdio -no-reboot \
    -append 'root=/dev/vda rw init=/init console=ttyS0 quiet panic=1' >boot.log 2>&1; then
    tail -60 boot.log >&2
    exit 1
fi
debugfs -R 'cat /report' root.img >report
if [[ ! -s report ]]; then tail -60 boot.log >&2; exit 1; fi
cat report
for line in "Guest kernel $release" \
    'test native_sources_decline_before_local_prefix_and_resume_per_file ... ok' \
    'verified vfat with two individual copies' \
    'verified ntfs3 with two individual copies' \
    'test mixed_mounts_fall_back_to_individual_source_observations ... ok' \
    'verified OPS mixed sources vfat ntfs3' \
    'PASS copy_mounts_native ext4 vfat ntfs3'; do
    [[ $(grep -Fxc "$line" report) == 1 ]] || exit 1
done
[[ $(grep -c '^test result:' report) == 2 ]]
[[ $(grep -c '^test result: ok\. 1 passed; 0 failed; 0 ignored; 0 measured;' report) == 2 ]]
