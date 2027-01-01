#!/usr/bin/env bash
# Only the disposable guest gets a software USB bus. No host USB passthrough.
set -euo pipefail
umask 077
source "$(dirname "$0")/network-guest-release.sh"
v=$(network_guest_release)
base=/var/tmp/dpfm
[[ -O "$base" && ! -L "$base" && $(findmnt -n -o FSTYPE -T "$base") == btrfs ]]
export CARGO_TARGET_DIR="$base/target-base" TMPDIR="$base/tmp"
exec 9>"$base/qa.lock"
flock -w 400 9
make mtp
run=$(mktemp -d "$base/usb.XXXXXXXX")
echo "USB guest: $run"
mkdir -p "$run/root"/{usr/{lib,bin},sys,dev,proc,mnt,run}
cc -O2 -std=c17 -Wall -Wextra -Werror tests/network/mtp_batch.c -o "$run/root/usr/bin/fixture"
cd "$run"
trap 'rm -rf -- "$run/root" "$run/disk"' EXIT
cp "$CARGO_TARGET_DIR/debug/hics-fm-mtp" root/usr/bin/
for i in bash mkdir mount modprobe ln sleep timeout sync;do cp -L "/usr/bin/$i" root/usr/bin/;done
for i in bin lib lib64;do ln -sfn usr/${i%64} root/$i;done
for i in root/usr/bin/*;do ldd "$i";done | awk '/=> \//{print $3} /^\s*\//{print $1}' | sed "s|^/lib64/|/usr/lib64/|" | sort -u | xargs -r cp -L -t root/usr/lib/
cp -r /usr/lib/gconv root/usr/lib/
for i in usb_f_fs dummy_hcd;do modprobe --set-version "$v" --show-depends "$i" |awk '/^insmod/{print $2}'|xargs -r cp --parents -t root/;done
cp /lib/modules/"$v"/modules.* root/lib/modules/"$v"/
touch root/hics-guest
cat >root/init <<'GUEST'
#!/bin/bash
export PATH=/usr/bin
mount -t proc proc /proc
mount -t sysfs sysfs /sys
trap 'echo b >/proc/sysrq-trigger' EXIT
set -ex
modprobe dummy_hcd
modprobe usb_f_fs
mount -t configfs none /sys/kernel/config
cd /sys/kernel/config/usb_gadget
mkdir test
cd test
echo 0x46f4 >idVendor
echo 0x0004 >idProduct
mkdir configs/c.1 functions/ffs.mtp
mount -t functionfs mtp /mnt
fixture &
worker=$!
timeout 3 bash -c 'until [[ -e /ready ]];do sleep 0.02;done'
ln -s functions/ffs.mtp configs/c.1/
echo dummy_udc.0 >UDC
timeout 5 bash -c 'until [[ -e /dev/bus/usb/001/002 ]];do sleep 0.05;done'
HICS_MTP_DATES=1 timeout 10 hics-fm-mtp 1 2 </dev/null >/listing
timeout 2 bash -c 'until [[ -e /batch-ok ]];do sleep 0.01;done'
kill "$worker"
wait "$worker" || [[ $? == 143 ]]
echo MTP-BATCH > /completed
sync
GUEST
chmod +x root/init
mkfs.ext4 -q -F -d root disk 128M
timeout 25 qemu-system-x86_64 -accel kvm -cpu host -m 384 -smp 2 -kernel "/lib/modules/$v/vmlinuz" -drive file=disk,if=virtio,format=raw -net none -display none -serial stdio -no-reboot -append 'root=/dev/vda rw init=/init console=ttyS0 quiet panic=1' >boot.log 2>&1
debugfs -R 'cat /completed' disk 2>/dev/null | grep -qx MTP-BATCH
debugfs -R 'dump /listing listing' disk 2>/dev/null
python3 -B - <<'PY'
import struct
from pathlib import Path
data = Path("listing").read_bytes()
magic, move, dirs = struct.unpack_from("<III", data)
assert magic == 0x3350544d and dirs == 0
offset = 12
rows = {}
while True:
    length, = struct.unpack_from("<I", data, offset)
    offset += 4
    if not length:
        break
    parent, = struct.unpack_from("<I", data, offset)
    assert parent == 0
    offset += 4
    name = data[offset:offset+length].decode()
    offset += length
    size, = struct.unpack_from("<Q", data, offset)
    offset += 8
    day, = struct.unpack_from("<I", data, offset)
    assert day == 20260101, day
    offset += 4
    assert name not in rows
    rows[name] = size
assert offset == len(data)
assert rows == {f"photo-{i:03}.jpg": 4096+i for i in range(1,101)}
print("PASS: 100 MTP objects, 1 GetObjectPropList, 0 GetObjectPropValue")
PY
