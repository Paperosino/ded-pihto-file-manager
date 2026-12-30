#!/usr/bin/env bash
# Arch Linux, KVM, built-in virtio-blk and ext4. Only the disposable disk is attached.
set -euo pipefail
umask 077
mtp_package=${HICS_GVFS_MTP_PACKAGE:-}
if [[ ${HICS_NATIVE_ONLY:-0} != 0 && ( ! -f $mtp_package || ! -r $mtp_package ) ]]; then
    echo 'Native MTP guest requires HICS_GVFS_MTP_PACKAGE pointing to a readable gvfs-mtp package' >&2
    exit 1
fi
source "$(dirname "$0")/network-guest-release.sh"
v=$(network_guest_release)
if [[ ${HICS_NFS_SQUASH:-0} == 1 ]]; then
    [[ ${HICS_NFS_BENCH:-0} == 0 && ${HICS_NATIVE_ONLY:-0} == 0 ]] || {
        echo 'NFS squash test requires a dedicated guest' >&2
        exit 1
    }
fi
rootdir=/var/tmp/dpfm
[[ -O $rootdir && ! -L $rootdir && $(findmnt -n -o FSTYPE -T "$rootdir") == btrfs ]]
# Optional second pass. Keep the same QA lock, build cache and scratch disk as the caller.
work_root=$rootdir
if [[ ${HICS_KBD_MTP:-0} == 1 ]]; then
    [[ ${HICS_NATIVE_ONLY:-0} == 6 ]]
fi
if [[ -n ${HICS_KVM_SCRATCH:-} || ${HICS_KBD_MTP:-0} == 1 ]]; then
    work_root=${HICS_KVM_SCRATCH:-${TMPDIR:?private disk-backed scratch required}}
    [[ $work_root == /* && -d $work_root && $(realpath -e "$work_root") == "$work_root" ]]
    [[ -O $work_root && $(stat -c %a "$work_root") == 700 ]]
    [[ $(findmnt -no FSTYPE -T "$work_root") =~ ^(ext4|btrfs)$ ]]
    export TMPDIR=$work_root CARGO_TARGET_DIR="$work_root/target-main"
else
    export CARGO_TARGET_DIR="$rootdir/target-base" TMPDIR="$rootdir/tmp"
fi
export CARGO_BUILD_JOBS="${CARGO_BUILD_JOBS:-2}"
if [[ $CARGO_BUILD_JOBS != 1 ]]; then export CARGO_BUILD_JOBS=2; fi
# A batch driver can already own this lock. Reopening its inode would
# contend with the parent until timeout. Always acquire the exclusive lock,
# even for an inherited descriptor pointing at the expected file.
if [[ ! /proc/self/fd/9 -ef "$rootdir/qa.lock" ]]; then
    exec 9>"$rootdir/qa.lock"
fi
flock -w 240 9
make mtp
if [[ ${HICS_NATIVE_ONLY:-0} == 6 ]];then
    cargo build --offline --locked -p hics-fm-app
fi
cargo build --offline --locked -p hics-fm-storage --example mount_acceptance --example phone_acceptance
guest_copy=()
if [[ ${HICS_NFS_SQUASH:-0} == 1 ]]; then
    cargo build --offline --locked -p hics-fm-cli -p hics-fm-app
    guest_copy=(HICS_COPY_INSTALL=/usr/bin/hics-fm-helper)
fi
env "${guest_copy[@]}" cargo build --offline --locked -p hics-fm-backend-local --example nfs_copy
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
work=$(mktemp -d "$work_root/mounts.XXXXXXXX")
echo "Guest output in $work/boot.log"
cd "$work"
trap 'rm -r -- "$work/root" "$work/disk" "$work/data" 2>/dev/null || true' EXIT
export TMPDIR=$PWD
mkdir -p root/{usr/{bin,lib},etc,proc,dev,sys,run,tmp,mnt,export,var/lib/nfs/{v4recovery,nfsdcltrack}}
for i in bin lib lib64;do ln -sfn usr/${i%64} root/$i;done
ln -sfn usr/bin root/sbin
for i in rofiles-fuse bash mount umount modprobe ip rpc.mountd rpc.nfsd exportfs mkdir cat sleep sync stat timeout touch rpcbind ls grep kill rm mv;do cp -L /usr/bin/$i root/usr/bin/;done
ln -sfn bash root/usr/bin/sh
cp "$CARGO_TARGET_DIR/debug/examples/mount_acceptance" root/usr/bin/check
cp "$CARGO_TARGET_DIR/debug/examples/nfs_copy" root/usr/bin/nfs-copy
strip root/usr/bin/check root/usr/bin/nfs-copy
if [[ ${HICS_NFS_SQUASH:-0} == 1 ]]; then
    cp "$CARGO_TARGET_DIR/debug/hics-fm-cli" root/usr/bin/
    strip root/usr/bin/hics-fm-cli
    cp -L /usr/bin/{getfattr,setfattr} root/usr/bin/
    "${CXX:-c++}" -std=c++20 -DHICS_COPY_ONLY "$OLDPWD"/native/ownership/{helper,copy_owner}.cpp \
        -o root/usr/bin/hics-fm-helper
fi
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
    if [[ ${HICS_NATIVE_ONLY:-0} == 5 ]];then
        mkdir -p root/var/tmp/dpfm data/HICS-MTP-test
        cp "$CARGO_TARGET_DIR/debug/examples/phone_acceptance" root/usr/bin/
        strip root/usr/bin/phone_acceptance
        for i in {1..100}; do printf 'fixture-%s' "$i" >"data/HICS-MTP-test/test-$i.jpg";done
        truncate -s 4M data/HICS-MTP-test/test-1.jpg
    fi
    writable=on
    if [[ ${HICS_NATIVE_ONLY:-0} == 3 ]];then writable=off;fi
    controller=usb-ehci
    if [[ ${HICS_NATIVE_ONLY:-0} == 4 ]];then
        controller=qemu-xhci
        writable=off
        for i in {1..897};do printf test >"data/file-$i.txt";done
        dd if=/dev/urandom of=data/large.bin bs=1000000 count=100 status=none
    fi
    usb=(-trace "enable=usb_mtp_command,file=$PWD/containers.log" -device "$controller" -device "usb-mtp,rootdir=$PWD/data,readonly=$writable")
    bsdtar xf "$mtp_package" -C root usr
    [[ -f root/usr/lib/gvfsd-mtp && -x root/usr/lib/gvfsd-mtp ]] || {
        echo 'Missing executable /usr/lib/gvfsd-mtp in guest package' >&2
        exit 1
    }
    cp -L /usr/bin/{dbus-daemon,dbus-uuidgen,udevadm} root/usr/bin/
    cp --parents /usr/lib/{gvfsd,gvfsd-fuse,gio/modules/libgvfsdbus.so,udev/mtp-probe,systemd/libsystemd-shared*.so} \
        /usr/share/dbus-1/services/org.gtk.vfs.Daemon.service /usr/lib/udev/rules.d/*mtp* \
        /usr/share/glib-2.0/schemas/gschemas.compiled root/
    cp -r /usr/lib/gconv root/usr/lib/
    ln -s ../../bin/udevadm root/usr/lib/systemd/systemd-udevd
    extra=(root/usr/lib/{gvfs*,gio/modules/*.so,udev/mtp-probe})
fi
if [[ ${HICS_NATIVE_ONLY:-0} == 6 || ${HICS_NFS_SQUASH:-0} == 1 ]];then
    cp "$CARGO_TARGET_DIR/debug/hics-fm-app" root/usr/bin/
    strip root/usr/bin/hics-fm-app
    cp -L /usr/bin/{setpriv,chmod,chown} root/usr/bin/
    cp --parents -r /usr/lib/locale/C.utf8 /usr/lib/qt6/qml/{QtQuick,QtQml,QtCore,QtMultimedia} /usr/lib/qt6/plugins/platforms/libqoffscreen.so \
        /usr/share/fonts/TTF/DejaVuSans.ttf root/
    mkdir -p root/etc/fonts
    echo '<fontconfig><dir>/usr/share/fonts</dir><cachedir prefix="xdg">fontconfig</cachedir></fontconfig>' >root/etc/fonts/fonts.conf
    mapfile -t qtplugins < <(find root/usr/lib/qt6 -name '*.so')
    extra+=("${qtplugins[@]}")
    if [[ ${HICS_NATIVE_ONLY:-0} == 6 ]]; then touch root/native-only root/picker-guest; fi
    if [[ ${HICS_KBD_MTP:-0} == 1 ]]; then
        g++ -std=c++20 -shared -fPIC -Wall -Wextra -Werror "$OLDPWD/qa/keyboard/storage-devices.cpp" \
            -o root/usr/lib/volume-keys.so $(pkg-config --cflags --libs Qt6Quick Qt6Test)
        extra+=(root/usr/lib/volume-keys.so)
        python3 -B "$OLDPWD/scripts/view_profile.py" root/var/tmp/dpfm/mtp-keys/config
    fi
fi
for i in root/usr/bin/* "${extra[@]}";do [[ $i == root/usr/bin/loopback ]] || ldd "$i";done|awk '/=> \//{print $3} /^\s*\//{print $1}'|grep -v ld-linux|sort -u|xargs -r cp -L -t root/usr/lib/
cp -L /lib64/ld-linux-x86-64.so.2 root/usr/lib/
modules=(nfsd nfsv4 fuse)
if [[ ${HICS_NFS_SQUASH:-0} == 1 ]]; then modules+=(nfsv3); fi
for i in "${modules[@]}";do modprobe --set-version "$v" --show-depends $i |awk '/^insmod/{print $2}'|xargs -r cp --parents -t root/;done
cp /lib/modules/$v/modules.* root/lib/modules/$v/
echo 'root:x:0:0:root:/:/bin/bash' >root/etc/passwd
echo 'nobody:x:65534:65534:nobody:/:/bin/bash' >>root/etc/passwd
echo 'root:x:0:' >root/etc/group
echo '127.0.0.1 localhost' >root/etc/hosts
echo '/export 127.0.0.1(rw,fsid=0,sync,no_subtree_check)' >root/etc/exports
touch root/etc/fstab root/export/probe
printf first >root/export/local-first
printf second >root/export/remote-second
chmod 644 root/export/{local-first,remote-second}
if [[ ${HICS_NFS_SQUASH:-0} == 1 ]]; then
    echo '/export 127.0.0.1(rw,fsid=0,sync,no_subtree_check,root_squash,anonuid=65534,anongid=65534)' >root/etc/exports
    mkdir -p root/var/lib/rpcbind
    ln -s ../run root/var/run
    echo 'rpc:x:32:32:Rpcbind Daemon:/var/lib/rpcbind:/usr/bin/nologin' >>root/etc/passwd
    echo 'rpc:x:32:' >>root/etc/group
    cp "$OLDPWD/qa/nfs/editor.sh" root/nfs-editor
    touch root/nfs-squash
    mkdir -m 777 root/export/squash root/export/mkdir-probe root/export/check-cleanup
    # The copy client drops to uid 65534. Permit traversal in this private
    # guest image only. Its enclosing host directory stays mode 0700.
    chmod 755 root
    chmod -R a+rX root/usr root/etc
fi
if [[ ${HICS_NFS_BENCH:-0} == 1 ]];then
    touch root/nfs-budget
    mkdir -m 777 root/export/budget
    for i in {1..999};do printf test >"root/export/budget/file-$i.txt";done
    dd if=/dev/urandom of=root/export/budget/large.bin bs=1000000 count=100 status=none
    chmod 644 root/export/budget/*
fi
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
# All profiles now open real files. Metadata-only probes can succeed
# inside the NFSv4 grace period while an ordinary OPEN still blocks.
echo 10 >/proc/fs/nfsd/nfsv4leasetime
echo 10 >/proc/fs/nfsd/nfsv4gracetime
versions=(-N 3)
if [[ -f /nfs-squash ]]; then
    modprobe nfsv3
    rpcbind -w
    versions=(-V 3)
    rpc.mountd -F -p 20048 -V 3 &
else
    rpcbind -w || true
    rpc.mountd -F -N 3 &
fi
exportfs -rav
rpc.nfsd "${versions[@]}" 4
mkdir -m 755 /export/vanish
timeout 10 mount -i -t nfs -o addr=127.0.0.1,clientaddr=127.0.0.1,vers=4.2,hard,actimeo=0 127.0.0.1:/vanish /mnt
rm -d /export/vanish
check stale
umount /mnt
timeout 10 mount -i -t nfs -o addr=127.0.0.1,clientaddr=127.0.0.1,vers=4.2,hard,actimeo=0 127.0.0.1:/ /mnt
stat /mnt/probe
timeout 25 cat /mnt/probe >/dev/null
if [[ -f /nfs-budget || -f /nfs-squash ]];then
    timeout 40 nfs-copy
    if [[ -f /nfs-squash ]]; then
        # Linux exposes POSIX ACLs via the NFSv3 ACL extension.
        mkdir /acl
        timeout 10 mount -i -t nfs -o addr=127.0.0.1,vers=3,proto=tcp,port=2049,mountport=20048,mountproto=tcp,nolock,actimeo=0 127.0.0.1:/export /acl
        timeout 15 nfs-copy --acl
        bash /nfs-editor
        # The guest uses a hard NFS mount. Leave the host network untouched.
        timeout -k 2 40 setpriv --reuid=65534 --regid=65534 --clear-groups nfs-copy --freeze-close &
        close_pid=$!
        timeout -k 2 18 setpriv --reuid=65534 --regid=65534 --clear-groups nfs-copy --freeze-cleanup &
        cleanup_pid=$!
        timeout 10 bash -c 'until [[ -f /var/tmp/dpfm/nfs/scratch/--freeze-close && -f /var/tmp/dpfm/nfs/scratch/--freeze-cleanup ]]; do sleep 0.05; done'
        rpc.nfsd 0
        [[ $(cat /proc/fs/nfsd/threads) == 0 ]]
        touch /run/nfs-offline
        wait "$cleanup_pid"
        [[ ! -e /export/squash/interrupted && ! -L /export/squash/interrupted ]]
        timeout -k 2 24 setpriv --reuid=65534 --regid=65534 --clear-groups nfs-copy --frozen-stat
        rpc.nfsd 4
        touch /run/nfs-resumed
        wait "$close_pid"
        for path in /export/{squash,check-cleanup}/interrupted; do
            [[ ! -e $path && ! -L $path ]]
        done
    fi
    echo MOUNTS-PASS > /completed
    sync
    exit 0
fi
grep nfs /proc/self/mountinfo
check live
timeout 15 nfs-copy --mixed-live
umount /mnt
timeout 10 mount -i -t nfs -o addr=127.0.0.1,clientaddr=127.0.0.1,vers=4.2,hard,actimeo=0 127.0.0.1:/ /mnt
rpc.nfsd 0
nfs-copy &
copy_pid=$!
check preflight &
preflight=$!
check cancel
check timeout
wait "$preflight"
wait "$copy_pid"
rpc.nfsd -N 3 4
check live
[[ ! -e /export/hics-frozen-copy && ! -e /run/hics-frozen-copy ]]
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
if [[ -f /native-only && ! -x /usr/lib/gvfsd-mtp ]]; then
    echo 'Native MTP fixture missing /usr/lib/gvfsd-mtp' >&2
    exit 1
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
if [[ -f /picker-guest ]];then
    # Only the emulator exists in this guest. Keep the product uid check intact.
    base=/var/tmp/dpfm/mtp-gui
    mkdir -p "$base"/{home,run,config,cache,data,state,scratch}
    touch "$base"/batch-fixture "$base"/home/{a,b,c}
    chmod 755 /var /var/tmp /var/tmp/dpfm /run
    chmod 700 "$base"/run
    chown -R 65534:65534 "$base"
    chown 65534:65534 /dev/bus/usb/001/002
    export HOME="$base/home" XDG_RUNTIME_DIR="$base/run" XDG_CONFIG_HOME="$base/config"
    export XDG_CACHE_HOME="$base/cache" XDG_STATE_HOME="$base/state" XDG_DATA_HOME="$base/data"
    export TMPDIR="$base/scratch" QT_QPA_PLATFORM=offscreen QT_QUICK_BACKEND=software
    export LANG=C.UTF-8 LANGUAGE=ru HICS_FM_UI_LANGUAGE=ru HICS_FM_SMOKE_BATCH_RENAME=1 HICS_FM_TEST_FLOW=mtp
    export HICS_FM_EXPECTED_ROWS=3 HICS_FM_SMOKE_OUTPUT="$base/frame" HICS_FM_REDUCED_MOTION=1
    export DBUS_SESSION_BUS_ADDRESS="unix:path=$base/no-bus" DBUS_SYSTEM_BUS_ADDRESS="unix:path=$base/no-system"
    timeout 40 setpriv --reuid=65534 --regid=65534 --clear-groups hics-fm-app --smoke-test
    if [[ -f /usr/lib/volume-keys.so ]]; then
        # The mouse picker proof and its downloaded file stay intact.
        base=/var/tmp/dpfm/mtp-keys
        mkdir -p "$base"/{home,run,cache,data,state,scratch}
        touch "$base"/home/{a,b,c}
        chmod 700 "$base"/run
        chown -R 65534:65534 "$base"
        export HOME="$base/home" XDG_RUNTIME_DIR="$base/run" XDG_CONFIG_HOME="$base/config"
        export XDG_CACHE_HOME="$base/cache" XDG_STATE_HOME="$base/state" XDG_DATA_HOME="$base/data"
        export TMPDIR="$base/scratch" HICS_KBD_CAMERA=1
        unset HICS_FM_SMOKE_BATCH_RENAME HICS_FM_TEST_FLOW HICS_FM_EXPECTED_ROWS HICS_FM_SMOKE_OUTPUT
        timeout 30 setpriv --reuid=65534 --regid=65534 --clear-groups bash -c \
            'export LD_PRELOAD=/usr/lib/volume-keys.so; exec hics-fm-app'
    fi
    echo MOUNTS-PASS > /completed
    sync
    exit 0
fi
if [[ -f /phone-budget ]];then
    timeout 30 phone_acceptance
    echo MOUNTS-PASS > /completed
    sync
    exit 0
fi
if [[ -f /usb-budget ]];then
    timeout 45 check mtp-budget
    echo MOUNTS-PASS > /completed
    sync
    exit 0
fi
if [[ -f /send-only ]];then
    timeout 15 check mtp-send
    echo MOUNTS-PASS > /completed
    sync
    exit 0
fi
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
if [[ ${HICS_NET_ENFORCE:-0} == 1 ]];then touch root/enforce-budget;fi
chmod +x root/init
if [[ ${HICS_NATIVE_ONLY:-0} == 1 ]]; then touch root/native-only; fi
if [[ ${HICS_NATIVE_ONLY:-0} == 5 ]]; then touch root/native-only root/phone-budget; fi
if [[ ${HICS_NATIVE_ONLY:-0} == 4 ]]; then touch root/native-only root/usb-budget; fi
if [[ ${HICS_NATIVE_ONLY:-0} == 3 ]]; then touch root/native-only root/send-only; fi
if [[ ${HICS_NATIVE_ONLY:-0} == 2 ]]; then touch root/native-only root/disconnect; fi
if [[ ${HICS_NFS_BENCH:-0} == 1 ]];then
    mkfs.ext4 -q -F -d root disk 1024M
else
    if [[ -f root/picker-guest || -f root/nfs-squash ]];then
        chmod a+rx root
        chmod -R a+rX root/usr root/etc
        mkfs.ext4 -q -F -d root disk 1024M
    else
        mkfs.ext4 -q -F -d root disk 512M
    fi
fi
if [[ ${HICS_NATIVE_ONLY:-0} == 1 ]];then
    ( timeout 20 bash -c 'until grep -qs MTP-WAIT-EVENT boot.log; do sleep 0.05; done' && printf new >data/new.jpg ) &
    changed=$!
fi
timeout 75 qemu-system-x86_64 -accel kvm -cpu host -m 768 -smp 2 -kernel /lib/modules/$v/vmlinuz -drive file=disk,if=virtio,format=raw -net none "${usb[@]}" -display none -serial stdio -no-reboot -append 'root=/dev/vda rw init=/init console=ttyS0 quiet panic=1' >boot.log 2>&1

grep '^PASS:' boot.log
if [[ ${HICS_NFS_SQUASH:-0} == 1 ]]; then
    grep -q '^PASS: NFS stat saturation, independent local metadata, cancellation and reap' boot.log
    grep -q '^PASS: NFS listing 130 sizes, 132 identities and both symlink states' boot.log
    grep -q '^PASS: NFS pinned tree size, hidden file, hardlink and external symlink' boot.log
    grep -q '^PASS: NFS mkdir checked parent, durable identity, collision and plain create' boot.log
    grep -q '^PASS: NFS empty file identity, exclusive create and symlink preserved' boot.log
    grep -q '^PASS: NFS listing open, local directory, cancellation, deadline and reap' boot.log
    grep -q '^PASS: NFS ACL server refusal and unchanged mode' boot.log
    grep -q '^PASS: NFS unprivileged copy owner denial' boot.log
    grep -q '^PASS: NFS interrupted worker stage removed without publication' boot.log
    grep -q '^PASS: NFS frozen cleanup, concurrent local listing and bounded reap' boot.log
    grep -q '^PASS: NFSv4 interrupted close, local listing and reap after resume' boot.log
    grep -q '^PASS: NFS root_squash ' boot.log
    grep -q '^PASS: NFS metadata CLI and Qt refused, original values preserved' boot.log
    for action in tag-add field-update rating comment; do
        grep -Fq "PASS: NFS Qt $action denied, server values preserved" boot.log
    done
    for frame in editor fields rating comment; do
        debugfs -R "dump /var/tmp/dpfm/nfs/$frame.png.result.png $frame.png" disk
        test -s "$frame.png"
    done
    python3 - "$PWD/boot.log" <<'PYTHON'
import json
import sys
from pathlib import Path
from PIL import Image
for frame in ("editor", "fields", "rating", "comment"):
    with Image.open(frame + ".png") as image:
        image.load()
rows = [json.loads(line.removeprefix("NFS_CLI ")) for line in
        Path(sys.argv[1]).read_text(errors="replace").splitlines() if line.startswith("NFS_CLI ")]
if (len(rows) != 2 or any(row.get("event") != "failed" or
        row.get("reason") != "The NFS server restricts changes to file metadata." or
        not row.get("op_id") for row in rows) or rows[0]["op_id"] == rows[1]["op_id"]):
    raise SystemExit("missing distinct NFS metadata refusal receipts")
PYTHON
    for key in user.hics-test user.xdg.tags user.hics.comment; do
        grep -Fq "PASS: strict NFS directory copy $key vfs.published " boot.log || {
            echo "Missing strict NFS directory denial for $key" >&2
            exit 1
        }
    done
elif [[ ${HICS_NATIVE_ONLY:-0} == 0 && ${HICS_NFS_BENCH:-0} == 0 ]]; then
    grep -q "^PASS: frozen NFS mixed window declined before publication" boot.log
    grep -q "^PASS: live NFS mixed window declined with per-file progress" boot.log
    probe_modes=(cancel timeout)
    if [[ -n $sshfs_package ]]; then probe_modes+=(frozen); fi
    for probe_mode in "${probe_modes[@]}"; do
        grep -q "^PASS: mounted $probe_mode local copy during child stall" boot.log
        grep -q "^PASS: mounted $probe_mode returned slots and reaped child" boot.log
    done
fi
# The VM can reset before its serial console drains. Require durable guest completion.
debugfs -R 'cat /completed' disk 2>/dev/null | grep -x 'MOUNTS-PASS' >/dev/null
if [[ -n $mtp_package ]]; then
    if [[ ${HICS_NATIVE_ONLY:-0} == 1 ]];then
        awk '/usb_mtp_command/ {counts[$5]++} END {
            printf "MTP GetObjectPropList=%d GetObjectPropValue=%d GetObjectInfo=%d\n",counts["0x9805,"],counts["0x9803,"],counts["0x1008,"]
            if (!counts["0x9805,"] && !counts["0x1008,"]) exit 1
        }' containers.log
    fi
    case ${HICS_NATIVE_ONLY:-0} in
        1) wait "$changed"; grep -q "^PASS: MTP picker generation" boot.log; grep -q '^PASS: MTP cached generation' boot.log ;;
        6) grep -q '^PASS: QML MTP nested picker and expired URI' boot.log
           if grep -Eq 'hics-fm-qml:|Qt depends on a UTF-8 locale' boot.log;then exit 1;fi
           debugfs -R 'dump /var/tmp/dpfm/mtp-gui/frame.network.png picker.png' disk 2>/dev/null
           debugfs -R 'dump /var/tmp/dpfm/mtp-gui/home/camera.txt picked.txt' disk 2>/dev/null
           cmp data/DCIM/Album/camera.txt picked.txt
           test -s picker.png
           if [[ ${HICS_KBD_MTP:-0} == 1 ]]; then
               [[ $(grep -c '^PASS: keyboard MTP DCIM/Album/camera.txt' boot.log) == 1 ]]
               debugfs -R 'dump /var/tmp/dpfm/mtp-keys/home/camera.txt keys.txt' disk 2>/dev/null
               cmp data/DCIM/Album/camera.txt keys.txt
           fi ;;
        5) grep -q '^PASS: 100 JPEG fixtures' boot.log ;;
        4) cmp data/large.bin data/HICS-*/large.bin
           echo "PASS: USB round-trip 100 MB"
           ;;
        3) python3 -B - <<'VERIFY'
from pathlib import Path
folder, = Path("data").glob("HICS-*")
assert len(list(folder.iterdir())) == 3
for i in range(3):
    assert (folder / f"pic-{i}.txt").read_bytes() == bytes([97+i]) * 131073
assert Path("data/camera.txt").read_bytes() == b"MTP via USB\n"
print("PASS: USB backing directory, three exact objects and existing file")
VERIFY
        ;;
        2) grep -q '^PASS: MTP unplug' boot.log ;;
        *) grep -q '^PASS: mounted mtp-drop ' boot.log ;;
    esac
fi
rm disk
