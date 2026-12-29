#!/usr/bin/env bash
# Run the exact linked O_PATH regression with the same libtest on each guest kernel.
set -euo pipefail
umask 077
cd "$(dirname "$0")/.."
source scripts/network-guest-release.sh
release=$(network_guest_release)
[[ $# == 1 && $1 == /* && -x $1 && -f $1 && -O $1 && ! -L $1 ]] || exit 2
binary=$(realpath -e -- "$1")
[[ $binary =~ /hics_fm_vfs-[[:xdigit:]]+$ ]] || exit 2
manifest="$(pwd -P)/crates/hics-fm-vfs/Cargo.toml"
base=/var/tmp/dpfm
[[ $EUID != 0 && $TMPDIR == "$base/tmp" && -O $base && -O $TMPDIR &&
   $(realpath -e "$TMPDIR") == "$TMPDIR" && $(findmnt -no FSTYPE -T "$TMPDIR") == btrfs &&
   -r /dev/kvm && -w /dev/kvm && ! -L $base/qa.lock ]]
if [[ ! /proc/self/fd/9 -ef "$base/qa.lock" ]]; then
    exec 9>>"$base/qa.lock"
fi
flock -n 9 || { echo "qa.lock busy" >&2; exit 1; }
work=$(mktemp -d "$TMPDIR/empty-path.XXXXXXXX")
trap 'rm -rf -- "$work"' EXIT
cd "$work"
mkdir -p root/{usr/{bin,lib},proc,dev,tmp}
for i in bin lib lib64; do ln -s "usr/${i%64}" "root/$i"; done
install -m 755 "$binary" root/usr/bin/vfs
# The libtest uses env!("CARGO_MANIFEST_DIR"). Copy only its actual input.
install -D -m 644 "$manifest" "root$manifest"
for tool in bash mount setpriv strace; do
    install -m 755 "/usr/bin/$tool" "root/usr/bin/$tool"
done
for exe in root/usr/bin/*; do LC_ALL=C ldd "$exe"; done >libraries
if grep -q 'not found' libraries; then cat libraries >&2; exit 1; fi
awk '/=> \// {print $3}' libraries | sort -u | xargs -r cp -L -t root/usr/lib/
cp -L /lib64/ld-linux-x86-64.so.2 root/usr/lib/
chmod 755 root root/usr root/usr/{bin,lib} root/usr/lib/* root/proc root/dev
chmod 1777 root/tmp
cat >root/init <<'GUEST'
#!/bin/bash
set -euo pipefail
export PATH=/usr/bin
mount -t proc proc /proc
trap 'echo b >/proc/sysrq-trigger' EXIT
echo "Guest kernel $(</proc/sys/kernel/osrelease)"
result=0
setpriv --reuid=1000 --regid=1000 --clear-groups --no-new-privs \
    strace -f -qq -s 512 -e trace=open,openat,openat2,statx -o /tmp/calls \
    /usr/bin/vfs --exact resolution::tests::read_pin_opens_path_only_file_with_independent_cursors \
    --test-threads=1 --show-output --color never || result=$?
printf '%s\n' "$(</tmp/calls)"
echo "LIBTEST_EXIT $result"
GUEST
chmod 755 root/init
mkfs.ext4 -q -F -d root root.img 192M
kernel="/lib/modules/$release/vmlinuz"
sha256sum "$binary" "$kernel" "$manifest"
if ! timeout -k 5 60 qemu-system-x86_64 -accel kvm -cpu host -smp 1 -m 512 \
    -kernel "$kernel" -no-user-config -nodefaults -nic none -display none -monitor none \
    -drive file=root.img,if=virtio,format=raw -serial stdio -no-reboot \
    -append 'root=/dev/vda rw init=/init console=ttyS0 quiet panic=1' >boot.log 2>&1; then
    tail -60 boot.log >&2
    exit 1
fi
tr -d '\r' <boot.log >report
cat report
python3 -B - "$release" "$manifest" <<'PYTHON'
from pathlib import Path
import re
import sys

release, manifest = sys.argv[1:]
lines = Path("report").read_text().splitlines()
name = "resolution::tests::read_pin_opens_path_only_file_with_independent_cursors"
if lines.count("Guest kernel " + release) != 1:
    sys.exit("guest kernel mismatch")
pins = [re.search(r'openat2\(\d+, "' + re.escape(manifest.lstrip("/")) +
                  r'", .*O_PATH.*RESOLVE_NO_MAGICLINKS.*RESOLVE_NO_SYMLINKS.*RESOLVE_BENEATH.*\)\s+= (\d+)$', line)
        for line in lines]
pins = [pin[1] for pin in pins if pin]
if len(pins) != 1:
    sys.exit("missing unique fixture pin, check build directory")
calls = [line for line in lines if re.search(r'openat2\(\d+, ""', line)]
if not calls:
    sys.exit("empty-path syscall not observed")
for line in calls:
    call = re.search(r'openat2\((\d+), "", \{flags=([^,]+), resolve=([^}]+)\}, 24\)\s+= (-?\d+)(?: ([A-Z0-9_]+))?', line)
    if not call or call[1] != pins[0]:
        sys.exit("unexpected empty-path source")
    flags = set(re.sub(r" /\* [^*]*\*/", "", call[2]).split("|"))
    strict = {"RESOLVE_NO_XDEV", "RESOLVE_NO_MAGICLINKS", "RESOLVE_NO_SYMLINKS", "RESOLVE_BENEATH"}
    access = {"O_RDONLY", "O_NOCTTY", "O_NONBLOCK", "O_CLOEXEC"}
    empty = {"O_EMPTYPATH", "0x4000000"}
    if not flags & empty or flags - empty - {"O_LARGEFILE"} != access or set(call[3].split("|")) != strict:
        sys.exit("unexpected empty-path flags")
    if call[4] == "-1":
        numeric = any(re.search(r'openat2\(\d+, "\d+", .*resolve=0', row) for row in lines)
        sys.exit(f"NOT STRICT {release} O_EMPTYPATH errno={call[5]} numeric_reopen={numeric}")
if len(calls) != 2 or any("thread-self/fd" in line or "/proc/self/fd" in line or "resolve=0" in line for line in lines):
    sys.exit("expected exactly two direct opens and no procfs fallback")
if (lines.count("LIBTEST_EXIT 0") != 1 or lines.count(f"test {name} ... ok") != 1 or
        sum(line.startswith("test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured;") for line in lines) != 1 or
        any(re.match(r"\s*(SKIP|BLOCKED)", line, re.I) for line in lines)):
    sys.exit("missing exact libtest success")
print(f"PASS strict O_EMPTYPATH {release} linked inode, independent cursors")
PYTHON
