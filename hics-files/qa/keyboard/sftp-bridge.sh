#!/usr/bin/env bash
# REQ-KBD-131. Disposable KVM guest, no external network or host mount.
set -euo pipefail
umask 077
source scripts/network-guest-release.sh
v=$(network_guest_release)
app=$(realpath -e "$1")
peer=$(realpath -e "$2")
out=$(realpath -m "$3")
mkdir "$out"
export TMPDIR="$out"
r="$out/root"
mkdir -p "$r"/{debug,scripts,dev,sys,proc,tmp,etc/fonts,usr/{bin,lib},run,work/{home,cache,config,run,data,state},var/tmp/dpfm/peer/.ssh}
trap 'rm -rf -- "$r" "$out/disk"' EXIT
g++ -std=c++20 -Wall -Wextra -Werror -fPIC -shared qa/keyboard/sftp-address.cpp -o "$r/probe.so" $(pkg-config --cflags --libs Qt6Quick Qt6Test Qt6DBus)
cc -std=c17 -Wall -Wextra -Werror -O2 native/hics-fm-fuse.c $(pkg-config --cflags --libs fuse3) -o "$r/debug/hics-fm-fuse"
cp "$app" "$r/debug/hics-fm-app"
cp "$peer" "$r/peer"
cp qa/keyboard/sftp-address.py "$r/scripts/batch-rename-smoke.py"
python3 -B scripts/view_profile.py "$r/work/config"
touch "$r/work/home/local" "$r/var/tmp/dpfm/peer/.sftp-test"
cd "$r"
ln -s usr/bin bin
ln -s usr/lib lib
ln -s usr/lib lib64
cp -L /usr/bin/{bash,cat,chmod,chown,mount,modprobe,ip,ssh-agent,fusermount3,setpriv,python3,timeout,grep} usr/bin/
ln -s bash usr/bin/sh
cp -r --parents /usr/lib/qt6/qml/{QtQuick,QtQml,QtCore,QtMultimedia} /usr/lib/qt6/plugins/platforms/libqoffscreen.so /usr/share/fonts/TTF/DejaVuSans.ttf /usr/lib/locale/C.utf8 .
py=$(python3 -c 'import sysconfig;print(sysconfig.get_path("stdlib"))')
tar -C / --exclude=site-packages --exclude=__pycache__ -cf - "${py#/}" | tar xf -
find usr/lib -type f -name '*.so' -print0 | xargs -0 ldd probe.so peer debug/* usr/bin/* 2>/dev/null | awk '/=> \//{print $3}' |sort -u | xargs -r cp -L -t usr/lib/
cp -L /lib64/ld-linux-x86-64.so.2 usr/lib/
modprobe --show-depends --set-version "$v" fuse |awk '/^insmod/{print $2}'|xargs -r cp --parents -t ./
mkdir -p "lib/modules/$v"
cp /lib/modules/"$v"/modules.* "lib/modules/$v/"
echo '<fontconfig><dir>/usr/share/fonts</dir><cachedir prefix="xdg">fontconfig</cachedir></fontconfig>' >etc/fonts/fonts.conf
printf 'root:x:0:0:root:/:/bin/bash\nnobody:x:65534:65534:nobody:/:/bin/bash\n' >etc/passwd
printf 'root:x:0:\nnobody:x:65534:\n' >etc/group
ln -s /proc/mounts etc/mtab
cat >init <<'GUEST'
#!/bin/bash
export PATH=/usr/bin
mount -t proc proc /proc
mount -t sysfs sysfs /sys
trap 'echo b >/proc/sysrq-trigger' EXIT
set -eu
ip link set lo up
modprobe fuse
chmod 666 /dev/fuse
chmod 1777 /tmp /var/tmp
chown 0:0 /usr/bin/fusermount3
chmod 4755 /usr/bin/fusermount3
chown -R 65534:65534 /work /var/tmp/dpfm
export HOME=/var/tmp/dpfm/peer ROUTE=address KBD_BRIDGE=1 XDG_RUNTIME_DIR=/work/run TMPDIR=/work/run
export XDG_STATE_HOME=/work/state XDG_CACHE_HOME=/work/cache XDG_CONFIG_HOME=/work/config XDG_DATA_HOME=/var/tmp/dpfm/peer/data
export LANG=C.UTF-8 QT_QPA_PLATFORM=offscreen QT_QUICK_BACKEND=software
export HICS_ISOLATED_SFTP=1 HICS_SFTP_LANG=en HICS_SFTP_GUI_CASE=/work CARGO_TARGET_DIR=/
timeout 70 setpriv --reuid=65534 --regid=65534 --clear-groups ssh-agent -a $'/var/tmp/dpfm/peer/agent-\xff.sock' /peer
if grep -q fuse.hics-fm /proc/self/mountinfo; then exit 1; fi
echo KBD-BRIDGE-PASS
GUEST
chmod +x init
chmod -R a+rX usr etc debug scripts
chmod 755 . var run peer probe.so
cd "$out"
mkfs.ext4 -q -F -d root disk 1024M
timeout 85 qemu-system-x86_64 -accel kvm -cpu host -m 768 -smp 2 -kernel "/lib/modules/$v/vmlinuz" -drive file=disk,if=virtio,format=raw -net none -display none -serial stdio -no-reboot -append 'root=/dev/vda rw init=/init console=ttyS0 quiet panic=1' >boot.log 2>&1
grep '^PASS keyboard FUSE read and release' boot.log
grep '^KBD-BRIDGE-PASS' boot.log
