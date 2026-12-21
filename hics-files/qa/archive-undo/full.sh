#!/usr/bin/env bash
# Run only against the second virtual disk in an isolated KVM guest.
set -euo pipefail
umask 077
cli=$(realpath "$1")
work=$(realpath -m "$2")
mkdir "$work"
cd "$work"
trap 'rm -rf -- root root.img small.img' EXIT
mkdir -p root/{usr/{lib,bin},proc,dev,mnt,state}
strip -o root/usr/bin/hics-fm-cli "$cli"
for i in bash mount dd sync mkdir rm grep cat; do cp -L "/usr/bin/$i" root/usr/bin/; done
for i in bin lib lib64; do ln -s "usr/${i%64}" "root/$i"; done
for i in root/usr/bin/*; do ldd "$i"; done | awk '/=> \//{print $3}' | sort -u | xargs -r cp -L -t root/usr/lib/
cp -L /lib64/ld-linux-x86-64.so.2 root/usr/lib/
python3 - <<'PY'
from zipfile import ZipFile
with ZipFile('root/in.zip','w') as archive:
    archive.writestr("verified",b"prefix")
    archive.writestr("large",bytes(28 << 20))
PY
cat >root/init <<'GUEST'
#!/bin/bash
export PATH=/usr/bin
mount -t proc proc /proc
trap 'echo b >/proc/sysrq-trigger' EXIT
set -eu
mount -o nodelalloc -t ext4 /dev/vdb /mnt
export HOME=/mnt XDG_DATA_HOME=/mnt/data XDG_STATE_HOME=/state
mkdir -m 700 /mnt/data
dd if=/dev/zero of=/mnt/reserve bs=1M count=2
status=0
hics-fm-cli --op extract /in.zip /mnt/output --json >/report || status=$?
cat /report
[[ $status == 1 && ! -e /mnt/output ]]
grep -q 'No space left on device' /report
grep -q '"event":"created".*/verified"' /report
begin=$(grep '"event":"begin"' /report)
[[ $begin =~ \"op\":\"([0-9A-Z]+)\" ]]
op=${BASH_REMATCH[1]}
dirs=(/mnt/.hics-extract-*.partial)
[[ ${#dirs[@]} == 1 && $(cat "${dirs[0]}/verified") == prefix && ! -e ${dirs[0]}/large ]]
rm /mnt/reserve
sync
hics-fm-cli --op undo-extract "$op" --json
[[ ! -e ${dirs[0]} && ! -e /mnt/output ]]
[[ $(cat /mnt/data/Trash/files/.hics-extract-*.partial/verified) == prefix ]]
echo 'ARCHIVE-GUEST-OK'
GUEST
chmod +x root/init
mkfs.ext4 -q -F -d root root.img 256M
mkfs.ext4 -q -m 0 -F small.img 24M
timeout 35 qemu-system-x86_64 -accel kvm -cpu host -m 384 -smp 2 -kernel "/lib/modules/$(uname -r)/vmlinuz" \
    -drive file=root.img,if=virtio,format=raw -drive file=small.img,if=virtio,format=raw \
    -net none -display none -serial stdio -no-reboot -append 'root=/dev/vda rw init=/init console=ttyS0 quiet panic=1' >boot.log 2>&1
grep -q ARCHIVE-GUEST-OK boot.log
echo 'PASS ENOSPC ext4 prefix and journal rollback after freeing reserve'
