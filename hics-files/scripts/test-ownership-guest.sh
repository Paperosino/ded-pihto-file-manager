#!/usr/bin/env bash
# Populate an unmounted ext4 image. No networking, host mounts or system bus.
set -euo pipefail
umask 077
cd "$(dirname "$0")/.."
source scripts/network-guest-release.sh
release=$(network_guest_release)
base=${HICS_OWNERSHIP_BUILD:?set private ownership build directory}
root=/var/tmp/dpfm
fs=btrfs
if [[ -n ${HICS_KVM_SCRATCH:-} ]]; then
    root=$HICS_KVM_SCRATCH
    fs=ext4
    [[ $root == /* && -d $root && -O $root && $(realpath -e "$root") == "$root" &&
       $(stat -c %a "$root") == 700 ]] || exit 2
fi
[[ $base =~ ^"$root"/ownership-[a-zA-Z0-9_-]+$ && -O $base && $(realpath "$base") == "$base" ]]
[[ $EUID != 0 && $TMPDIR == "$base/tmp" && $(realpath "$TMPDIR") == "$TMPDIR" && -O $TMPDIR ]]
[[ $(findmnt -T "$base" -no FSTYPE) == "$fs" && -r /dev/kvm && -w /dev/kvm ]]
[[ $# == 0 || ( $# == 1 && $1 =~ ^--(gui|gui-partial|gui-cancel|revoke|accounts|system-copy|devices)$ ) ]] || exit 2
out=${OWNERSHIP_OUTPUT:-$base}
[[ $out == "$base" || ( $out =~ ^"$base"/tmp/ci-[[:alnum:]_]{8}$ &&
     -d $out && -O $out && $(realpath "$out") == "$out" && $(stat -c %a "$out") == 700 ) ]]
scratch=$TMPDIR
if [[ $out != "$base" ]]; then scratch=$out; fi
work=$(mktemp -d "$scratch/kvm-XXXXXXXX")
trap 'rm -rf -- "$work"' EXIT
r=$work/root
mkdir -p "$r"/{sys,proc,dev,run,tmp,root,var/{tmp,lib/{dbus,polkit-1}},etc/{pam.d,systemd/system,polkit-1/rules.d},usr/{bin,lib/{systemd,security,polkit-1},share/{dbus-1/system.d,polkit-1/{actions,rules.d}}}}
for i in bin sbin lib lib64; do ln -s "usr/${i%64}" "$r/$i"; done
ln -s bin "$r/usr/sbin"
cp "$base/native/native/ownership/"{hics-fm-helper,ownership-guest-client} "$r/usr/bin/"
cp native/ownership/org.hics.files.chown.policy.in "$r/usr/share/polkit-1/actions/org.hics.files.chown.policy"
cp -L /usr/bin/{bash,pkaction,mount,mkfifo,cat,chmod,chown,mkdir,ln,touch,stat,grep,sleep,runuser,setpriv,script,pkttyagent,openssl,dbus-daemon,busctl,systemctl,loginctl,timeout,tty,id,head} "$r/usr/bin/"
install -m 0755 /usr/bin/unix_chkpwd "$r/usr/bin/unix_chkpwd"
ln -s bash "$r/usr/bin/sh"
cp -L /usr/lib/systemd/{systemd,systemd-executor,systemd-logind,systemd-user-runtime-dir,libsystemd-shared-*.so} "$r/usr/lib/systemd/"
cp -L /usr/lib/security/pam_{unix,systemd,permit,rootok}.so "$r/usr/lib/security/"
cp -L /usr/lib/polkit-1/{polkitd,polkit-agent-helper-1} "$r/usr/lib/polkit-1/"
cp /usr/share/dbus-1/system.conf "$r/usr/share/dbus-1/"
cp /usr/share/dbus-1/system.d/org.freedesktop.{PolicyKit1,login1,systemd1}.conf "$r/usr/share/dbus-1/system.d/"
if [[ $# == 0 ]]; then
    cp "$base/native/hics-copy-owner" "$r/usr/bin/"
fi
result=$out/guest.log
size=768M
memory=384
plugins=()
extra_disk=()
if [[ ${1:-} == --devices ]]; then
    result=$out/guest-devices.log
    [[ ! -e $result && ! -L $result ]]
    size=1536M
    mkdir -p "$r"/{etc/udev/rules.d,usr/lib/udisks2,var/lib/udisks2} "$work/volume"
    ln -s /proc/self/mounts "$r/etc/mtab"
    touch "$r/etc/fstab" "$r/etc/crypttab"
    cp "$base/debug/examples/ownership_device" "$r/usr/bin/"
    cp -L /usr/bin/{udevadm,umount} "$r/usr/bin/"
    cp -L /usr/lib/systemd/systemd-udevd "$r/usr/lib/systemd/"
    cp /usr/lib/systemd/system/systemd-udevd{.service,-kernel.socket,-varlink.socket} "$r/etc/systemd/system/"
    cp scripts/ownership-guest/guest-disks.service "$r/etc/systemd/system/"
    cp /usr/lib/udisks2/udisksd "$r/usr/lib/udisks2/"
    cp -L /usr/lib/libblkid.so.1 /usr/lib/libbd_*.so.3 "$r/usr/lib/"
    plugins=("$r/usr/lib/udisks2/udisksd" "$r"/usr/lib/libbd_*.so.3)
    cp /usr/share/dbus-1/system.d/org.freedesktop.UDisks2.conf "$r/usr/share/dbus-1/system.d/"
    cp /usr/share/polkit-1/actions/org.freedesktop.UDisks2.policy "$r/usr/share/polkit-1/actions/"
    cp scripts/ownership-guest/device.rules "$r/etc/polkit-1/rules.d/00-device.rules"
    cat >"$r/etc/udev/rules.d/60-guest.rules" <<'GUEST'
SUBSYSTEM=="block", KERNEL=="vdb", IMPORT{builtin}="blkid"
SUBSYSTEM=="block", KERNEL=="vdb", ENV{ID_FS_LABEL}=="HICS_TEST", ENV{UDISKS_SYSTEM}="0"
GUEST
    printf 'guest-only\n' >"$work/volume/proof"
    chmod 755 "$work/volume"
    chmod 644 "$work/volume/proof"
    mkfs.ext4 -q -F -O ^has_journal -d "$work/volume" -L HICS_TEST \
        -U 3870ef46-4242-4123-a222-000000000061 "$work/medium" 32M
    extra_disk=(-drive "file=$work/medium,if=virtio,format=raw,readonly=on")
    sha256sum "$work/medium" >"$work/before"
    sha256sum "$r/usr/bin/ownership_device" "$r/usr/lib/udisks2/udisksd" "$r/usr/lib/polkit-1/polkitd"
fi
if [[ ${1:-} == --system-copy ]]; then
    result=$out/guest-system-copy.log
    for suffix in .log -denied.jsonl -allowed.jsonl -revoked.jsonl -payload; do
        artifact=${result%.log}$suffix
        [[ ! -e $artifact && ! -L $artifact ]] || exit 1
    done
    size=1536M
    cp native/ownership/org.hics.files.publish.policy.in "$r/usr/share/polkit-1/actions/org.hics.files.publish.policy"
    cp "$base/native/native/ownership/hics-fm-admin-copy" "$r/usr/bin/"
    cp "$base/debug/hics-fm-cli" "$r/usr/bin/"
    sha256sum "$r/usr/bin/hics-fm-cli"
    cp -L /usr/bin/{sync,cmp} "$r/usr/bin/"
fi
if [[ ${1:-} == --accounts ]]; then
    result=$out/guest-accounts.log
    touch "$r/accounts-mode"
fi
if [[ ${1:-} == --revoke ]]; then
    result=$out/guest-revoke.log
    touch "$r/revoke-mode"
fi
if [[ ${1:-} == --gui* ]]; then
    checks=()
    if [[ $1 == --gui-partial ]]; then
        touch "$r/gui-partial"
        checks=(--partial)
    elif [[ $1 == --gui-cancel ]]; then
        touch "$r/gui-cancel"
        for suffix in log png pending.png payload stat; do
            artifact=$out/guest-gui-cancel.$suffix
            [[ ! -e $artifact && ! -L $artifact ]] || exit 1
        done
    fi
    result=$out/guest${1#-}.log
    size=1536M
    memory=896
    cp "$base/debug/hics-fm-app" "$r/usr/bin/"
    sha256sum "$r/usr/bin/hics-fm-app"
    cp -a --parents /usr/lib/qt6/qml/{QtQuick,QtQml,QtMultimedia,QML,QtCore,Qt5Compat} \
        /usr/lib/qt6/plugins/{platforms/libqoffscreen.so,iconengines,imageformats/libqsvg.so} \
        /usr/share/fonts/TTF/DejaVuSans{,-Bold}.ttf "$r/"
    mkdir -p "$r/etc/fonts" "$r/usr/lib/qt6/plugins/generic"
    echo '<fontconfig><dir>/usr/share/fonts/TTF</dir><cachedir>/tmp/fonts</cachedir></fontconfig>' >"$r/etc/fonts/fonts.conf"
    # Reuse only within this job's private output directory.
    driver=$work/libownershipguest.so
    if [[ $out != "$base" ]]; then driver=$out/libownershipguest.so; fi
    if [[ ! -f $driver ]]; then
        cp scripts/ownership-guest/gui.cpp qa/cancel-routes/progress_frame.h "$work/"
        (
            cd "$work"
            echo '{"Keys":["ownershipguest"]}' >gui.json
            /usr/lib/qt6/moc gui.cpp -o gui.moc
            c++ -fPIC -shared -std=c++20 gui.cpp -o "$driver" $(pkg-config --cflags --libs Qt6Quick)
        )
    fi
    cp "$driver" "$r/usr/lib/qt6/plugins/generic/"
    mapfile -t plugins < <(find "$r/usr/lib/qt6" -type f -name '*.so')
fi
for i in "${plugins[@]}" "$r"/usr/{bin/*,lib/{security,polkit-1,systemd}/*}; do ldd "$i"; done |
    awk '/=> \// && !/libsystemd-shared/{print $3}' | sort -u | xargs -r cp -L -t "$r/usr/lib/"
mkdir "$r/usr/lib/locale"
cp -r /usr/lib/locale/C.utf8 "$r/usr/lib/locale/"
cp -L /lib64/ld-linux-x86-64.so.2 "$r/usr/lib/"
cp scripts/ownership-guest/{init,exercise,session} "$r/"
cp scripts/ownership-guest/units/* "$r/etc/systemd/system/"
ln -s ownership.target "$r/etc/systemd/system/default.target"
cat >"$r/etc/passwd" <<'GUEST'
root:x:0:0:Administrator:/root:/bin/bash
dbus:x:81:81:System bus:/:/bin/false
polkitd:x:102:102:Authorization:/var/lib/polkit-1:/bin/false
caller:x:2101:2101:Caller:/var/tmp/ownership-fixture:/bin/bash
recipient:x:2102:2102:Recipient:/:/bin/false
nobody:x:65534:65534:Nobody:/:/bin/false
GUEST
awk -F: '{print $1":x:"$4":"}' "$r/etc/passwd" >"$r/etc/group"
printf 'tty:x:5:\nwheel:x:10:\n' >>"$r/etc/group"
printf 'NAME=OwnershipGuest\nID=ownership\n' >"$r/etc/os-release"
printf 'passwd: files\ngroup: files\nshadow: files\nhosts: files\n' >"$r/etc/nsswitch.conf"
printf 'auth required pam_rootok.so\naccount required pam_permit.so\nsession required pam_systemd.so class=user-light type=tty\n' >"$r/etc/pam.d/runuser"
printf 'auth required pam_unix.so\naccount required pam_unix.so\n' >"$r/etc/pam.d/polkit-1"
cat >"$r/usr/share/dbus-1/system.d/org.hics.Files.Helper1.conf" <<'GUEST'
<busconfig>
  <policy user="root"><allow own="org.hics.Files.Helper1"/></policy>
  <policy context="default">
    <allow send_destination="org.hics.Files.Helper1" send_interface="org.hics.Files.Helper1" send_member="Chown"/>
    <allow send_destination="org.hics.Files.Helper1" send_interface="org.hics.Files.Helper1" send_member="Cancel"/>
    <allow send_destination="org.hics.Files.Helper1" send_interface="org.hics.Files.Helper1" send_member="Publish"/>
  </policy>
</busconfig>
GUEST
if [[ ${1:-} == --gui* ]]; then
    cp scripts/ownership-guest/gui-exercise "$r/exercise"
    cp /usr/bin/sync "$r/usr/bin/"
fi
if [[ ${1:-} == --system-copy ]]; then
    cp scripts/ownership-guest/system-copy "$r/exercise"
fi
if [[ ${1:-} == --devices ]]; then
    cp scripts/ownership-guest/devices "$r/exercise"
    install -m755 scripts/ownership-guest/device-decision "$r/usr/bin/"
fi
chmod -R a+rX "$r"
chmod 755 "$r"/{init,exercise,session}
mkfs.ext4 -q -F -N 225000 -d "$r" "$work/disk" "$size"
log=$work/boot.log
status=0
timeout 150 qemu-system-x86_64 -no-user-config -nodefaults -accel kvm -cpu host -smp 1 -m "$memory" \
  -kernel "/lib/modules/$release/vmlinuz" -drive "file=$work/disk,if=virtio,format=raw" \
  "${extra_disk[@]}" -nic none -display none -serial stdio -no-reboot \
  -append 'root=/dev/vda rw init=/init console=ttyS0 quiet panic=1 hics_ownership_test=1 systemd.log_color=no systemd.log_target=console systemd.show_status=no' >"$log" 2>&1 || status=$?
tr -d '\r' <"$log" >"$result"
if [[ $status != 0 ]]; then
    tail -25 "$result" >&2
    exit "$status"
fi
if [[ ${1:-} == --gui* ]]; then
    debugfs -R "dump /var/tmp/ownership-fixture/gui-result.png $work/gui.png" "$work/disk"
    [[ -s $work/gui.png ]]
    mv "$work/gui.png" "${result%.log}.png"
    if [[ $1 == --gui-cancel ]]; then
        debugfs -R "dump /var/tmp/ownership-fixture/gui-pending.png $work/pending.png" "$work/disk"
        mv "$work/pending.png" "${result%.log}.pending.png"
        file=/var/tmp/ownership-fixture/home/file2.txt
        debugfs -R "dump $file $work/payload" "$work/disk"
        mv "$work/payload" "${result%.log}.payload"
        LC_ALL=C debugfs -R "stat $file" "$work/disk" >"${result%.log}.stat"
        python3 -B qa/ux-owner/check.py "$result"
        exit 0
    fi
    python3 -B scripts/ownership-guest/test_gui_verify.py "$result" "${checks[@]}"
    python3 -B scripts/ownership-guest/gui_verify.py "$result" "${checks[@]}"
elif [[ ${1:-} == --devices ]]; then
    sha256sum -c "$work/before"
    python3 -B scripts/ownership-guest/devices_verify.py "$result"
elif [[ ${1:-} == --system-copy ]]; then
    debugfs -R "dump /etc/hics-admin.conf $work/admin" "$work/disk"
    cmp "$work/admin" <(printf 'copy-fixture\n')
    python3 -B scripts/ownership-guest/admin_verify.py "$result" || { tail -35 "$result" >&2; exit 1; }
    for name in denied allowed revoked; do
        debugfs -R "dump /root/$name.jsonl $work/$name.jsonl" "$work/disk"
    done
    debugfs -R "dump /etc/hics-copy-test/new $work/payload" "$work/disk"
    python3 -B scripts/ownership-guest/system_copy_verify.py "$result" "$work" || { tail -25 "$result" >&2; exit 1; }
    mv "$work/payload" "${result%.log}-payload"
    for name in denied allowed revoked; do
        mv "$work/$name.jsonl" "${result%.log}-$name.jsonl"
    done
elif [[ ${1:-} == --revoke ]]; then
    python3 -B scripts/ownership-guest/revoke_verify.py "$result"
elif [[ ${1:-} == --accounts ]]; then
    python3 -B scripts/ownership-guest/accounts_verify.py "$result"
else
    [[ $(grep -Fxc 'PASS copy-fd root=refused group=2102 foreign=EPERM inode=stable mode=600' "$result") == 1 ]]
    python3 -B scripts/ownership-guest/verify.py "$result"
    python3 -B scripts/ownership-guest/test_verify.py "$result"
fi
