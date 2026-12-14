#!/usr/bin/env bash
# Fill only the second virtual disk in an isolated KVM guest. No host mount.
set -euo pipefail
umask 077
cd "$(dirname "$0")/.."
base=/var/tmp/dpfm
[[ -O $base && ! -L $base && $(findmnt -n -o FSTYPE -T "$base") == btrfs ]]
exec 9>"$base/qa.lock"
flock -w 900 9
export TMPDIR=$base/tmp CARGO_TARGET_DIR=$base/target-base
work=$(mktemp -d "$base/full.XXXXXXXX")
echo "Guest output in $work/boot.log"
trap 'rm -rf -- "$work/root" "$work/root.img" "$work/cache.img"' EXIT
mkdir -p "$work/root"/{usr/{lib,bin},proc,dev,mnt}
cargo test --offline --locked -p hics-fm-core --lib --no-run --message-format=json >"$work/build"
binary=$(python3 - "$work/build" <<'PY'
import json, sys
with open(sys.argv[1]) as log:
    binary, = (m['executable'] for m in map(json.loads, log) if m.get('executable') and m['target']['name']=='hics_fm_core')
print(binary)
PY
)
cd "$work"
cp "$binary" root/usr/bin/check
strip root/usr/bin/check
for i in bash mount dd sync mkdir; do cp -L "/usr/bin/$i" root/usr/bin/; done
for i in bin lib lib64; do ln -s "usr/${i%64}" "root/$i"; done
for i in root/usr/bin/*; do ldd "$i"; done | awk '/=> \//{print $3}' | sort -u | xargs -r cp -L -t root/usr/lib/
cp -L /lib64/ld-linux-x86-64.so.2 root/usr/lib/
cat >root/init <<'GUEST'
#!/bin/bash
export PATH=/usr/bin
mount -t proc proc /proc
trap 'echo b >/proc/sysrq-trigger' EXIT
set -ex
mount -o nodelalloc -t ext4 /dev/vdb /mnt
mkdir -m 700 /mnt/thumbnails /mnt/thumbnails/normal
if dd if=/dev/zero of=/mnt/filler bs=4096; then exit 1; fi
for n in {1..12}; do sync; dd if=/dev/zero of=/mnt/reserve$n bs=1024 2>/dev/null || true; done
sync
HICS_FM_TEST_FULL_FS=/mnt check a_real_full_disk_yields_no_space --nocapture
sync
GUEST
chmod +x root/init
mkfs.ext4 -q -F -d root root.img 96M
mkfs.ext4 -q -m 0 -F cache.img 24M
timeout 35 qemu-system-x86_64 -accel kvm -cpu host -m 384 -smp 2 -kernel "/lib/modules/$(uname -r)/vmlinuz" \
    -drive file=root.img,if=virtio,format=raw -drive file=cache.img,if=virtio,format=raw \
    -net none -display none -serial stdio -no-reboot -append 'root=/dev/vda rw init=/init console=ttyS0 quiet panic=1' >boot.log 2>&1
grep -q 'No space left on device' boot.log
grep -q 'test result: ok. 1 passed' boot.log
if grep -q SKIPPED boot.log; then exit 1; fi
echo "PASS thumbnail cache on full ext4"
