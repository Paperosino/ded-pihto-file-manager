#!/usr/bin/env bash
# Run the caller's exact libtest binary as uid 1000 against a guest-only ext4 inode.
set -euo pipefail
umask 077
binary=$(realpath -e -- "${1:?expected acl_codec test executable}")
kernel=$(realpath -e -- "${HICS_FM_TEST_ACL_KERNEL:?select a trusted local Linux kernel}")
base=${TMPDIR:-/var/tmp/dpfm/tmp}
case "$(findmnt -n -o FSTYPE -T "$base")" in tmpfs|ramfs|"") exit 1 ;; esac
work=$(mktemp -d "$base/acl-guest.XXXXXXXX")
trap 'rm -rf -- "$work"' EXIT
cd "$work"
mkdir -p root/{proc,dev,usr/{bin,lib}}
cp -- "$binary" root/usr/bin/acl-test
for i in bash mount setpriv chmod; do cp -L "/usr/bin/$i" root/usr/bin/; done
for i in bin lib lib64; do ln -s "usr/${i%64}" "root/$i"; done
for i in root/usr/bin/*; do ldd "$i"; done | awk '/=> \//{print $3}' | sort -u | xargs -r cp -L -t root/usr/lib/
cp -L /lib64/ld-linux-x86-64.so.2 root/usr/lib/
chmod 755 root root/usr root/usr/bin root/usr/lib root/usr/bin/* root/usr/lib/*
cat >root/init <<'GUEST'
#!/bin/bash
export PATH=/usr/bin
set -eu
mount -t proc proc /proc
trap 'echo b >/proc/sysrq-trigger' EXIT
printf 'disposable\n' > /foreign-acl-fixture
chmod 0644 /foreign-acl-fixture
setpriv --reuid=1000 --regid=1000 --clear-groups --no-new-privs /usr/bin/acl-test --exact foreign_owner_acl_change_is_permission_denied --nocapture
echo ACL_GUEST_FINISHED
GUEST
chmod 755 root/init
mkfs.ext4 -q -F -d root root.img 192M
timeout 35 qemu-system-x86_64 -no-user-config -nodefaults -accel kvm -cpu host -smp 1 -m 256     -kernel "$kernel" -drive file=root.img,if=virtio,format=raw -nic none -display none     -serial stdio -no-reboot -append 'root=/dev/vda rw init=/init console=ttyS0 quiet panic=1 hics.acl_guest=1' >boot.log 2>&1 ||
    { tail -25 boot.log >&2; exit 1; }
tr -d '\r' <boot.log >result
if grep -qE 'SKIPPED|FAILED|panicked' result ||
   ! grep -Fxq 'test foreign_owner_acl_change_is_permission_denied ... ok' result ||
   ! grep -q '^test result: ok. 1 passed; 0 failed; 0 ignored;' result ||
   ! grep -Fxq ACL_GUEST_FINISHED result; then
    tail -25 result >&2
    exit 1
fi
echo 'PASS ACL on disposable ext4 guest under UID 1000'
