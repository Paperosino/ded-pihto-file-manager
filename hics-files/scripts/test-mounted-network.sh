#!/usr/bin/env bash
# Arch Linux, KVM, built-in virtio-blk and ext4. Only the disposable disk is attached.
set -euo pipefail
umask 077
rootdir=/var/tmp/dpfm
[[ -O $rootdir && ! -L $rootdir && $(findmnt -n -o FSTYPE -T "$rootdir") == btrfs ]]
export CARGO_TARGET_DIR="$rootdir/target-base" TMPDIR="$rootdir/tmp" CARGO_BUILD_JOBS=2
exec 9>"$rootdir/qa.lock"
flock -w 240 9
make mtp
cargo build --offline --locked -p hics-fm-storage --example mount_acceptance
mtp_package=${HICS_GVFS_MTP_PACKAGE:-}
if [[ -n $mtp_package ]]; then
    mtp_package=$(realpath "$mtp_package")
    expected=$(pacman -Sp --print-format '%h' gvfs-mtp | tail -1)
    [[ $(sha256sum "$mtp_package" | cut -d' ' -f1) == "$expected" ]]
fi
sshfs_package=${HICS_SSHFS_PACKAGE:-}
if [[ -n $sshfs_package ]];then
    sshfs_package=$(realpath "$sshfs_package")
    digest=$(pacman -Sp --print-format '%h' extra/sshfs | tail -1)
    [[ $(sha256sum "$sshfs_package" | cut -d' ' -f1) == "$digest" ]]
fi
work=$(mktemp -d "$rootdir/mounts.XXXXXXXX")
echo "Guest output in $work/boot.log"
cd "$work"
trap 'rm -r -- "$work/root" "$work/disk" "$work/data" 2>/dev/null || true' EXIT
export TMPDIR=$PWD
v=$(uname -r)
mkdir -p root/{usr/{bin,lib},etc,proc,dev,sys,run,tmp,mnt,export,var/lib/nfs/{v4recovery,nfsdcltrack}}
for i in bin lib lib64;do ln -sfn usr/${i%64} root/$i;done
ln -sfn usr/bin root/sbin
for i in rofiles-fuse bash mount umount modprobe ip rpc.mountd rpc.nfsd exportfs mkdir cat sleep sync stat timeout touch rpcbind ls grep kill rm mv;do cp -L /usr/bin/$i root/usr/bin/;done
ln -sfn bash root/usr/bin/sh
cp "$CARGO_TARGET_DIR/debug/examples/mount_acceptance" root/usr/bin/check
strip root/usr/bin/check
cp /etc/{netconfig,services,protocols} root/etc/
usb=()
extra=()
if [[ -n $sshfs_package ]]; then
    bsdtar xf "$sshfs_package" -C root usr/bin/sshfs
    cp /usr/lib/ssh/sftp-server root/usr/bin/
    cp /usr/bin/fusermount3 root/usr/bin/
    printf '%s\n' '#!/bin/bash' 'exec /usr/bin/sftp-server' >root/usr/bin/loopback
    chmod +x root/usr/bin/loopback
fi
if [[ -n $mtp_package ]]; then
    mkdir -p data root/{root,var/lib/dbus}
    mkdir -p data/DCIM/Album
    printf nested >data/DCIM/Album/camera.txt
    echo 'MTP via USB' >data/camera.txt
    cp "$CARGO_TARGET_DIR/debug/hics-fm-mtp" root/usr/bin/
    for i in {1..100};do printf 'image-%s' "$i" >"data/photo-$i.jpg";done
    truncate -s 96M data/large.bin
    usb=(-trace "enable=usb_mtp_command,file=$PWD/containers.log" -device usb-ehci -device "usb-mtp,rootdir=$PWD/data,readonly=on")
    bsdtar xf "$mtp_package" -C root usr
    cp -L /usr/bin/{dbus-daemon,dbus-uuidgen,udevadm} root/usr/bin/
    cp --parents /usr/lib/{gvfsd,gvfsd-fuse,gio/modules/libgvfsdbus.so,udev/mtp-probe,systemd/libsystemd-shared*.so} \
        /usr/share/dbus-1/services/org.gtk.vfs.Daemon.service /usr/lib/udev/rules.d/*mtp* \
        /usr/share/glib-2.0/schemas/gschemas.compiled root/
    cp -r /usr/lib/gconv root/usr/lib/
    ln -s ../../bin/udevadm root/usr/lib/systemd/systemd-udevd
    extra=(root/usr/lib/{gvfs*,gio/modules/*.so,udev/mtp-probe})
fi
for i in root/usr/bin/* "${extra[@]}";do [[ $i == root/usr/bin/loopback ]] || ldd "$i";done|awk '/=> \//{print $3} /^\s*\//{print $1}'|grep -v ld-linux|sort -u|xargs -r cp -L -t root/usr/lib/
cp -L /lib64/ld-linux-x86-64.so.2 root/usr/lib/
for i in nfsd nfsv4 fuse;do modprobe --show-depends $i |awk '/^insmod/{print $2}'|xargs -r cp --parents -t root/;done
cp /lib/modules/$v/modules.* root/lib/modules/$v/
echo 'root:x:0:0:root:/:/bin/bash' >root/etc/passwd
echo 'nobody:x:65534:65534:nobody:/:/bin/bash' >>root/etc/passwd
echo 'root:x:0:' >root/etc/group
echo '127.0.0.1 localhost' >root/etc/hosts
echo '/export 127.0.0.1(rw,fsid=0,sync,no_subtree_check)' >root/etc/exports
touch root/etc/fstab root/export/probe
chmod 755 root/export
chmod 644 root/export/probe
cat >root/init <<'GUEST'
#!/bin/bash
export PATH=/usr/bin
mount -t proc proc /proc
mount -t sysfs sysfs /sys
trap 'echo b >/proc/sysrq-trigger' EXIT
set -ex
ip link set lo up
if [[ ! -f /native-only ]];then
modprobe nfsd
modprobe nfsv4
mount -t nfsd nfsd /proc/fs/nfsd
rpcbind -w || true
rpc.mountd -F -N 3 &
exportfs -rav
rpc.nfsd -N 3 4
mkdir -m 755 /export/vanish
timeout 10 mount -i -t nfs -o addr=127.0.0.1,clientaddr=127.0.0.1,vers=4.2,hard,actimeo=0 127.0.0.1:/vanish /mnt
rm -d /export/vanish
check stale
umount /mnt
timeout 10 mount -i -t nfs -o addr=127.0.0.1,clientaddr=127.0.0.1,vers=4.2,hard,actimeo=0 127.0.0.1:/ /mnt
stat /mnt/probe
grep nfs /proc/self/mountinfo
check live
umount /mnt
timeout 10 mount -i -t nfs -o addr=127.0.0.1,clientaddr=127.0.0.1,vers=4.2,hard,actimeo=0 127.0.0.1:/ /mnt
rpc.nfsd 0
check preflight &
preflight=$!
check cancel
check timeout
wait "$preflight"
rpc.nfsd -N 3 4
check live
umount /mnt
modprobe fuse
rofiles-fuse /export /mnt -f -o subtype=rofiles &
daemon=$!
timeout 6 bash -c 'until grep -q " /mnt .* - fuse\." /proc/self/mountinfo;do sleep 0.05;done'
check fuse
kill -KILL "$daemon"
wait "$daemon" || true
check gone
umount /mnt
if [[ -x /usr/bin/sshfs ]];then
    sshfs fixture:/export /mnt -f -o ssh_command=/usr/bin/loopback &
    daemon=$!
    timeout 5 bash -c 'until grep -q " /mnt .* - fuse.sshfs" /proc/self/mountinfo;do sleep 0.05;done'
    check fuse
    kill -STOP "$daemon"
    check frozen
    kill -KILL "$daemon"
    wait "$daemon" || true
    check gone
    umount /mnt
    echo PASS: sshfs disconnect
fi
fi
if [[ -x /usr/lib/gvfsd-mtp ]];then
modprobe fuse
export HOME=/root XDG_RUNTIME_DIR=/run/user/0
mkdir -p "$XDG_RUNTIME_DIR"
export DBUS_SESSION_BUS_ADDRESS=unix:path=/run/session
dbus-uuidgen --ensure
echo '<busconfig><type>session</type><listen>unix:path=/run/session</listen><standard_session_servicedirs/><policy context="default"><allow own="*"/><allow send_destination="*"/><allow receive_sender="*"/></policy></busconfig>' >/etc/session.conf
dbus-daemon --fork --config-file=/etc/session.conf
/usr/lib/systemd/systemd-udevd --daemon
timeout 4 bash -c "until test -e /dev/bus/usb/001/002 || test -e /dev/bus/usb/002/002; do sleep 0.05;done"
udevadm trigger --action=add --subsystem-match=usb
udevadm settle -t 4
if [[ -f /native-only ]];then
if [[ ! -f /disconnect ]]; then
    timeout 12 check mtp-native
    echo MOUNTS-PASS
echo MOUNTS-PASS > /completed
sync
    exit 0
fi
timeout 12 check mtp-disconnect >/run/drop.log 2>&1 &
client=$!
timeout 5 bash -c 'until grep -q MTP-TRANSFER /run/drop.log;do sleep 0.01;done' || { cat /run/drop.log; exit 1; }
echo 1 >/sys/bus/usb/devices/1-1/remove
wait "$client" || { cat /run/drop.log; exit 1; }
cat /run/drop.log
echo MOUNTS-PASS
echo MOUNTS-PASS > /completed
sync
exit 0
fi
/usr/lib/gvfsd &
daemon=$!
timeout 3 bash -c "until grep -q gvfs /proc/self/mountinfo;do sleep 0.05;done"
ls /dev/bus/usb/*/
grep -E 'MTP|ID_MODEL' /run/udev/data/c189:*
timeout 10 check mtp
kill -STOP "$daemon"
timeout 7 check mtp-drop >/run/drop.log &
client=$!
timeout 2 bash -c 'until grep -q MTP-ADMITTED /run/drop.log; do sleep 0.05;done' || { cat /run/drop.log; exit 1; }
echo 1 >/sys/bus/usb/devices/1-1/remove
wait "$client"
cat /run/drop.log
fi
echo MOUNTS-PASS
echo MOUNTS-PASS > /completed
sync
GUEST
chmod +x root/init
if [[ ${HICS_NATIVE_ONLY:-0} == 1 ]]; then touch root/native-only; fi
if [[ ${HICS_NATIVE_ONLY:-0} == 2 ]]; then touch root/native-only root/disconnect; fi
mkfs.ext4 -q -F -d root disk 512M
if [[ ${HICS_NATIVE_ONLY:-0} == 1 ]];then
    ( timeout 20 bash -c 'until grep -qs MTP-WAIT-EVENT boot.log; do sleep 0.05; done' && printf new >data/new.jpg ) &
    changed=$!
fi
timeout 75 qemu-system-x86_64 -accel kvm -cpu host -m 768 -smp 2 -kernel /lib/modules/$v/vmlinuz -drive file=disk,if=virtio,format=raw -net none "${usb[@]}" -display none -serial stdio -no-reboot -append 'root=/dev/vda rw init=/init console=ttyS0 quiet panic=1' >boot.log 2>&1

grep '^PASS:' boot.log
# The VM can reset before its serial console drains. Require durable guest completion.
debugfs -R 'cat /completed' disk 2>/dev/null | grep -qx 'MOUNTS-PASS'
if [[ -n $mtp_package ]]; then
    if [[ ${HICS_NATIVE_ONLY:-0} == 1 ]];then
        awk '/usb_mtp_command/ {counts[$5]++} END {
            printf "MTP GetObjectPropList=%d GetObjectPropValue=%d GetObjectInfo=%d\n",counts["0x9805,"],counts["0x9803,"],counts["0x1008,"]
            if (!counts["0x9805,"] && !counts["0x1008,"]) exit 1
        }' containers.log
    fi
    case ${HICS_NATIVE_ONLY:-0} in
        1) wait "$changed"; grep -q '^PASS: MTP cached generation' boot.log ;;
        2) grep -q '^PASS: MTP unplug' boot.log ;;
        *) grep -q '^PASS: mounted mtp-drop ' boot.log ;;
    esac
fi
rm disk
