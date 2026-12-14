#!/usr/bin/env bash
# The host's inotify settings are never changed. Use the packaged CLI on a
# private virtio disk, with neither host mounts nor networking in the guest.
set -euo pipefail
umask 077
cd "$(dirname "$0")/.."
base=/var/tmp/dpfm
[[ -O "$base" && ! -L "$base" && $(findmnt -n -o FSTYPE -T "$base") == btrfs ]]
export CARGO_TARGET_DIR="$base/target-base" TMPDIR="$base/tmp"
exec 9>"$base/qa.lock"
flock -w 400 9
cargo build --offline --locked -p hics-fm-cli
run=$(mktemp -d "$base/watch.XXXXXXXX")
echo "Watch guest: $run"
cd "$run"
trap 'rm -rf -- "$run/root" "$run/disk"' EXIT
mkdir -p root/{usr/{lib,bin},dev,proc,tree/before,plain,budget/one/two}
strip -o root/usr/bin/hics-fm-cli "$CARGO_TARGET_DIR/debug/hics-fm-cli"
for i in bash mkdir mount sync; do cp -L "/usr/bin/$i" root/usr/bin/; done
for i in bin lib lib64;do ln -sfn usr/${i%64} root/$i;done
for i in root/usr/bin/*;do ldd "$i";done | awk '/=> \//{print $3} /^\s*\//{print $1}' | sed 's|^/lib64/|/usr/lib64/|' | sort -u | xargs -r cp -L -t root/usr/lib/
cat >root/init <<'GUEST'
#!/bin/bash
export PATH=/usr/bin
mount -t proc proc /proc
trap 'echo b >/proc/sysrq-trigger' EXIT
set -eu
[[ $$ == 1 ]]
echo 1 >/proc/sys/fs/inotify/max_queued_events
echo 128 >/proc/sys/fs/inotify/max_user_watches
expect() {
    local line
    read -r -t 5 -u "$pipe" line
    echo "$line"
    [[ $line == *"\"event\":\"$1\""* && $line == *'"id":1,'* ]]
    if [[ -n ${2:-} ]]; then
        [[ $line == *"\"native\":$2,"* && $line == *"\"polling\":$3}"* ]]
    fi
}
start() {
    coproc OBS { exec hics-fm-cli watch "$@"; }
    pid=$OBS_PID
    pipe=${OBS[0]}
}
stop() {
    kill "$pid"
    wait "$pid" || [[ $? == 143 ]]
}
start /tree --depth 3
expect ready 2 0
# Freeze only this reader so that later changes really cannot fit.
kill -STOP "$pid"
mkdir /tree/lost /tree/lost/child /tree/before/also-lost
kill -CONT "$pid"
expect overflow
expect rescan 5 0
# Both old and previously unknown branches must be armed after recovery.
mkdir /tree/lost/child/next
expect rescan 6 0
mkdir /tree/before/after
expect rescan 7 0
stop
start /plain
expect ready
kill -STOP "$pid"
mkdir /plain/a /plain/b /plain/c
kill -CONT "$pid"
expect overflow
expect rescan
mkdir /plain/d
expect rescan
stop
# Guest-only half-budget and a real ENOSPC by exhausting the remaining marks.
echo 4 >/proc/sys/fs/inotify/max_user_watches
start /budget --depth 2
expect ready 2 1
mkdir /budget/one/two/new
expect rescan 2 1
stop
echo 128 >/proc/sys/fs/inotify/max_user_watches
start /budget --depth 3
expect ready 4 0
echo 1 >/proc/sys/fs/inotify/max_user_watches
mkdir /budget/extra
expect rescan 1 4
mkdir /budget/one/two/after
expect rescan 1 5
stop
echo WATCH-PASS >/completed
sync
GUEST
chmod +x root/init
mkfs.ext4 -q -F -d root disk 128M
timeout 40 qemu-system-x86_64 -accel kvm -cpu host -m 384 -smp 2 \
    -kernel "/lib/modules/$(uname -r)/vmlinuz" -drive file=disk,if=virtio,format=raw \
    -net none -display none -serial stdio -no-reboot \
    -append 'root=/dev/vda rw init=/init console=ttyS0 quiet panic=1' >boot.log 2>&1
cat boot.log
debugfs -R 'cat /completed' disk 2>/dev/null | grep -qx WATCH-PASS
echo 'PASS real overflow, re-registration, shared limits and ENOSPC'
