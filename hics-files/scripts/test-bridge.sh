#!/usr/bin/env bash
# Only the disposable disk is attached. No host mounts or network.
set -euo pipefail
umask 077
base=/var/tmp/dpfm
[[ -O "$base" && ! -L "$base" && $(findmnt -n -o FSTYPE -T "$base") == btrfs ]]
export CARGO_TARGET_DIR="$base/target-base" TMPDIR="$base/tmp" CARGO_BUILD_JOBS=2
exec 9>"$base/qa.lock"
flock -w 240 9
make bridge
cargo build --offline --locked -p hics-fm-storage --example sftp_acceptance
work=$(mktemp -d "$base/bridge.XXXXXXXX")
echo "Guest output in $work/boot.log"
cc -std=c17 -Wall -Wextra -Werror -O2 -DBRIDGE_TEST_SHORT_IDLE native/hics-fm-fuse.c $(pkg-config --cflags --libs fuse3) -o "$work/short"
cd "$work"
trap 'rm -r -- "$work/root" "$work/disk" "$work/short" 2>/dev/null || true' EXIT
v=$(uname -r)
mkdir -p root/{usr/{bin,lib},etc,proc,dev,sys,run/user/0,var/tmp/dpfm/test/.ssh}
for i in bin lib lib64;do ln -sfn usr/${i%64} root/$i;done
ln -sfn usr/bin root/sbin
cp -L /usr/bin/{bash,sync,chown,mv,mount,modprobe,ip,cat,timeout,fusermount3,umount,grep,ls,kill,sleep} root/usr/bin/
ln -sfn bash root/usr/bin/sh
cp "$CARGO_TARGET_DIR/debug/examples/sftp_acceptance" root/usr/bin/check
cp "$CARGO_TARGET_DIR/debug/hics-fm-fuse" root/usr/bin/
cp short root/usr/bin/short
strip root/usr/bin/check
for i in root/usr/bin/*;do ldd "$i";done|awk '/=> \//{print $3} /^\s*\//{print $1}'|grep -v ld-linux|sort -u|xargs -r cp -L -t root/usr/lib/
cp /usr/lib/gio-launch-desktop root/usr/lib/
cp -L /lib64/ld-linux-x86-64.so.2 root/usr/lib/
modprobe --show-depends fuse |awk '/^insmod/{print $2}'|xargs -r cp --parents -t root/
mkdir -p "root/lib/modules/$v"
cp /lib/modules/$v/modules.* root/lib/modules/$v/
echo 'root:x:0:0:root:/:/bin/bash' >root/etc/passwd
echo 'root:x:0:' >root/etc/group
touch root/etc/fstab root/var/tmp/dpfm/test/.sftp-test
ln -s /proc/mounts root/etc/mtab
mkdir -p root/usr/share/{applications,mime} root/etc/xdg
cp -r /usr/share/mime/. root/usr/share/mime/
cat >root/usr/bin/handler <<'HANDLER'
#!/bin/bash
set -eu
[[ $# == 1 ]]
printf '%s' "$1" >/run/handler-tmp
mv /run/handler-tmp /run/handler-result
HANDLER
chmod +x root/usr/bin/handler
for field in u f; do
    cat >"root/usr/share/applications/reader-$field.desktop" <<DESKTOP
[Desktop Entry]
Name=Reader
Type=Application
Exec=/usr/bin/handler %$field
MimeType=text/plain;
DESKTOP
done
update-desktop-database root/usr/share/applications
cat >root/init <<'GUEST'
#!/bin/bash
export PATH=/usr/bin
mount -t proc proc /proc
mount -t sysfs sysfs /sys
trap 'echo b >/proc/sysrq-trigger' EXIT
set -ex
ip link set lo up
modprobe fuse
export HOME=/var/tmp/dpfm/test XDG_RUNTIME_DIR=/run/user/0 HICS_ISOLATED_SFTP=1 HICS_BRIDGE_CASE=1
chown 0:0 "$XDG_RUNTIME_DIR"
printf '[Default Applications]\ntext/plain=reader-u.desktop;\n' >/etc/xdg/mimeapps.list
HICS_BRIDGE_CASE=uri timeout 6 check
mv /run/handler-result /run/direct
printf '[Default Applications]\ntext/plain=reader-f.desktop;\n' >/etc/xdg/mimeapps.list
HICS_BRIDGE_CASE=local timeout 6 check
timeout 10 check
HICS_BRIDGE_CASE=crash check &
owner=$!
timeout 4 bash -c 'until test -f /run/ready;do sleep 0.03;done'
if grep 'fuse.hics-fm' /proc/self/mountinfo | grep -q allow_other; then exit 1;fi
grep 'fuse.hics-fm' /proc/self/mountinfo
kill -KILL "$owner"
wait "$owner" || true
timeout 4 bash -c 'while grep -q fuse.hics-fm /proc/self/mountinfo;do sleep 0.03;done'
HICS_BRIDGE_CASE=reap timeout 4 check
echo PASS: crash and restart
mv /usr/bin/fusermount3 /usr/bin/disabled
HICS_BRIDGE_CASE=missing timeout 4 check
mv /usr/bin/disabled /usr/bin/fusermount3
echo PASS: direct fallback
HICS_BRIDGE_CASE=lookup timeout 7 check
HICS_BRIDGE_CASE=read timeout 23 check
mv /usr/bin/short /usr/bin/hics-fm-fuse
HICS_BRIDGE_CASE=idle timeout 5 check
echo BRIDGE-PASS
echo BRIDGE-PASS > /completed
sync
GUEST
chmod +x root/init
mkfs.ext4 -q -F -d root disk 256M
timeout 65 qemu-system-x86_64 -accel kvm -cpu host -m 768 -smp 2 -kernel /lib/modules/$v/vmlinuz -drive file=disk,if=virtio,format=raw -net none -display none -serial stdio -no-reboot -append 'root=/dev/vda rw init=/init console=ttyS0 quiet panic=1' >boot.log 2>&1
tail -15 boot.log
# The VM can reset before its serial console drains. Require durable guest completion.
debugfs -R 'cat /completed' disk 2>/dev/null | grep -qx 'BRIDGE-PASS'
