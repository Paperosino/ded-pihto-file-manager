#!/usr/bin/env bash
# T4 loop mounts stay inside a disposable KVM guest. No host mounts or networking.
set -euo pipefail
umask 077
cd "$(dirname "$0")/.."
base=/var/tmp/dpfm
[[ -O $base && ! -L $base && $(findmnt -n -o FSTYPE -T "$base") == btrfs ]]
exec 9>"$base/qa.lock"
flock -w 900 9
export TMPDIR=$base/tmp CARGO_TARGET_DIR=$base/target-base
# Only propagate guest paths below the dedicated disk-backed directory.
guest_dir=${HICS_TEST_IMG_DIR:-/var/tmp/hics-fs}
[[ "$guest_dir" =~ ^/var/tmp/[a-zA-Z0-9_-]+$ ]] || { echo "Invalid guest image directory" >&2; exit 1; }
work=$(mktemp -d "$base/matrix.XXXXXXXX")
echo "Guest output in $work/boot.log"
trap 'rm -rf -- "$work/root" "$work/root.img"' EXIT
mkdir -p "$work/root"/{usr/{lib,bin},proc,sys,dev,mnt,tmp,etc,run/mount} "$work/root$guest_dir"
printf '%s\n' "$guest_dir" >"$work/root/image-directory"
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

install_guest_test copy -p hics-fm-backend-local --test copy
install_guest_test hardlinks -p hics-fm-backend-local --test hardlink
install_guest_test metadata -p hics-fm-backend-local --test copy_metadata
rustc --edition=2024 --test -D warnings tests/fs_fixture.rs -o "$work/root/usr/bin/matrix"
cd "$work"
touch root/hics-loop-guest
cp /etc/mke2fs.conf root/etc/
ln -s /proc/mounts root/etc/mtab
modules=(loop xfs)
if [[ -x /usr/bin/mkfs.f2fs ]] && modinfo -n f2fs >/dev/null 2>&1; then
    cp -L /usr/bin/mkfs.f2fs root/usr/bin/
    modprobe --show-depends f2fs >dependencies
    while read -r action path _; do
        if [[ $action == insmod ]]; then
            module=${path##*/}
            modules+=("${module%%.*}")
            echo "/${module%%.*}.ko" >>root/f2fs-modules
        fi
    done <dependencies
fi
for module in "${modules[@]}"; do
    file=$(modinfo -n "$module")
    case "$file" in
        '(builtin)') ;;
        *.ko.zst) zstd -qd "$file" -o "root/$module.ko" ;;
        *.ko) cp "$file" "root/$module.ko" ;;
        *) echo "Unsupported module $file" >&2; exit 1 ;;
    esac
done
for i in bash mount umount insmod losetup mkfs.ext4 mkfs.btrfs mkfs.xfs; do cp -L "/usr/bin/$i" root/usr/bin/; done
for i in bin lib lib64; do ln -s "usr/${i%64}" "root/$i"; done
for i in root/usr/bin/*; do ldd "$i"; done | awk '/=> \//{print $3}' | sort -u | xargs -r cp -L -t root/usr/lib/
cp -L /lib64/ld-linux-x86-64.so.2 root/usr/lib/
chmod 755 root root/usr root/usr/bin root/usr/lib root/usr/bin/* root/usr/lib/*
cat >root/init <<'GUEST'
#!/bin/bash
export PATH=/usr/bin
mount -t proc proc /proc
trap 'echo b >/proc/sysrq-trigger' EXIT
set -eu
mount -t sysfs sysfs /sys
read -r HICS_TEST_IMG_DIR </image-directory
export HICS_TEST_IMG_DIR
for module in /loop.ko /xfs.ko; do
    if [[ -f $module ]]; then insmod "$module"; fi
done
if [[ ! -x /usr/bin/mkfs.f2fs ]]; then
    echo "SKIP(f2fs: mkfs or kernel module unavailable)"
else
    if [[ -f /f2fs-modules ]]; then
        while read -r module; do insmod "$module" || break; done </f2fs-modules
    fi
    if [[ $(</proc/filesystems) == *f2fs* ]]; then
        : >/f2fs-ready
    else
        echo "SKIP(f2fs: filesystem unavailable after loading modules)"
    fi
fi
/usr/bin/matrix --include-ignored --test-threads=1 --nocapture
echo "PASS disk matrix"
GUEST
chmod +x root/init
mkfs.ext4 -q -F -d root root.img 1G
timeout 120 qemu-system-x86_64 -accel kvm -cpu host -m 768 -smp 2 -kernel "/lib/modules/$(uname -r)/vmlinuz" \
    -drive file=root.img,if=virtio,format=raw -net none -display none -serial stdio -no-reboot \
    -append 'root=/dev/vda rw init=/init console=ttyS0 quiet panic=1' >boot.log 2>&1 || { tail -40 boot.log; exit 1; }
if ! grep -q '^PASS disk matrix' boot.log || ! grep -q 'test result: ok. 2 passed;' boot.log; then
    tail -40 boot.log
    exit 1
fi
grep -E 'PASS |test result:|SKIP\(' boot.log
echo "disk cases passed=$(grep -cE 'PASS (ext4|btrfs|xfs|f2fs)/' boot.log) skipped_filesystems=$(grep -c '^SKIP(' boot.log)"
