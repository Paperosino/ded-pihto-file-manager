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
trap 'rm -rf -- "$work/root" "$work/root.img" "$work/cache.img"' EXIT
mkdir -p "$work/root"/{usr/{lib,bin},proc,dev,mnt}
cargo build --offline --locked -p hics-fm-backend-local --example removal_guest
binary="$CARGO_TARGET_DIR/debug/examples/removal_guest"
touch "$work/root/removal-guest"
mkdir "$work/root"/{data,data/Trash}
chmod 755 "$work/root"/{data,data/Trash}
cd "$work"
cp "$binary" root/usr/bin/check
strip root/usr/bin/check
for i in bash mkdir mount chmod setpriv chattr; do cp -L "/usr/bin/$i" root/usr/bin/; done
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
chmod 1777 /mnt
export XDG_DATA_HOME=/data
mkdir /mnt/.Trash
chmod 1777 /mnt/.Trash
setpriv --reuid=1000 --regid=1000 --clear-groups /usr/bin/check shared
chmod 0777 /mnt/.Trash
setpriv --reuid=1000 --regid=1000 --clear-groups /usr/bin/check private
setpriv --reuid=1000 --regid=1000 --clear-groups /usr/bin/check access
/usr/bin/check immutable
/usr/bin/check busy
/usr/bin/check readonly
GUEST
chmod +x root/init
mkfs.ext4 -q -F -d root root.img 96M
mkfs.ext4 -q -m 0 -F cache.img 24M
timeout 35 qemu-system-x86_64 -accel kvm -cpu host -m 384 -smp 2 -kernel "/lib/modules/$(uname -r)/vmlinuz" \
    -drive file=root.img,if=virtio,format=raw -drive file=cache.img,if=virtio,format=raw \
    -net none -display none -serial stdio -no-reboot -append 'root=/dev/vda rw init=/init console=ttyS0 quiet panic=1' >boot.log 2>&1
for scenario in shared private access immutable busy readonly; do
    grep -q "PASS guest $scenario retained source" boot.log || { tail -25 boot.log; exit 1; }
done
grep "PASS guest" boot.log
