#!/usr/bin/env bash
# Arch Linux, KVM. No host mounts or network devices. Run all writes on a private ext4 disk.
set -euo pipefail
umask 077
cli=$(realpath "$1")
sshfs=$(realpath "${HICS_SSHFS:-/usr/bin/sshfs}")
parent=${TMPDIR:-/var/tmp/dpfm/tmp}
[[ $(findmnt -T "$parent" -no FSTYPE) != tmpfs && $(findmnt -T "$parent" -no FSTYPE) != ramfs ]]
work=$(mktemp -d "$parent/archive-guest.XXXXXXXX")
trap 'rm -rf -- "$work"' EXIT
cd "$work"
v=$(uname -r)
mkdir -p root/{usr/{lib,bin},etc,proc,sys,dev,home,run,mnt,export}
for i in bin lib lib64;do ln -s usr/${i%64} root/$i;done
ln -s usr/bin root/sbin
for i in bash modprobe mount umount strace grep sleep timeout cmp fusermount3;do cp -L /usr/bin/$i root/usr/bin/;done
cp -L "$sshfs" root/usr/bin/sshfs
cp /usr/lib/ssh/sftp-server root/usr/bin/
cp "$cli" root/usr/bin/fm
strip root/usr/bin/fm
ln -s bash root/usr/bin/sh
for i in root/usr/bin/*;do ldd "$i";done | awk '/=> \//{print $3}' | sort -u | xargs -r cp -L -t root/usr/lib/
cp -L /lib64/ld-linux-x86-64.so.2 root/usr/lib/
modprobe --show-depends fuse | awk '/^insmod/{print $2}' | xargs -r cp --parents -t root/
mkdir -p root/lib/modules/"$v"
cp /lib/modules/"$v"/modules.* root/lib/modules/"$v"/
echo 'root:x:0:0:root:/:/bin/bash' >root/etc/passwd
echo 'root:x:0:' >root/etc/group
printf '%s\n' '#!/bin/bash' 'exec /usr/bin/sftp-server -R' >root/usr/bin/loopback
chmod +x root/usr/bin/loopback
python3 -B - <<'PY'
import zipfile
with zipfile.ZipFile("root/export/sample.zip","w") as archive, archive.open("item","w") as entry, open("root/payload","wb") as raw:
    block=bytes(range(256))*4096
    for _ in range(32):
        raw.write(block)
        entry.write(block)
PY
cat >root/init <<'GUEST'
#!/bin/bash
[[ $$ == 1 ]] || exit 1
export PATH=/usr/bin TMPDIR=/home HOME=/home
mount -t proc proc /proc
mount -t sysfs sysfs /sys
trap 'echo b >/proc/sysrq-trigger' EXIT
set -ex
modprobe fuse
strace -f -yy -o /local -e trace=sendfile fm --op extract /export/sample.zip /dest --json
grep -q 'sendfile(.*sample.zip' /local
cmp /payload /dest/item
echo PASS-STORE
sshfs fixture:/export /mnt -f -o ssh_command=/usr/bin/loopback,direct_io &
server=$!
timeout 6 bash -c 'until grep -q " /mnt .* - fuse.sshfs" /proc/self/mountinfo;do sleep .03;done'
uri=archive:///mnt/sample.zip!/item
strace -f -yy -o /trace -e trace=mmap,read,pread64 fm read "$uri" >/copy
cmp /payload /copy
grep -q 'read(.*</mnt/sample.zip>' /trace
if grep -q 'mmap(.*</mnt/sample.zip>' /trace;then exit 1;fi
echo PASS-NO-MAPPING
strace -f -yy -o /interrupt -e trace=mmap,read,pread64 fm read "$uri" >/partial &
client=$!
timeout 6 bash -c 'until grep -qs "read(.*</mnt/sample.zip>.*262144)" /interrupt;do sleep .005;done'
kill "$server"
status=0
wait "$client" || status=$?
[[ $status == 3 && ! -s /partial ]]
if grep -q 'mmap(.*</mnt/sample.zip>' /interrupt;then exit 1;fi
echo PASS-SSHFS-INTERRUPT
GUEST
chmod +x root/init
mkfs.ext4 -q -F -d root disk 512M
timeout 60 qemu-system-x86_64 -accel kvm -cpu host -m 768 -smp 2 \
    -kernel /lib/modules/"$v"/vmlinuz -drive file=disk,if=virtio,format=raw -net none \
    -display none -serial stdio -no-reboot -append 'root=/dev/vda rw init=/init console=ttyS0 quiet panic=1' >boot.log 2>&1 || { tail -24 boot.log;exit 1; }
grep -q '^PASS-SSHFS-INTERRUPT' boot.log || { tail -24 boot.log;exit 1; }
grep '^PASS-' boot.log
