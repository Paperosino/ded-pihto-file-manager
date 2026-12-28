#!/usr/bin/env bash
# Independent Weston and isolated root identity, never host privilege elevation.
set -euo pipefail
cd "$(dirname "$0")/.."
prefix=${1:?pass the private Weston prefix}
export TMPDIR="${TMPDIR:-/var/tmp/dpfm/tmp}"
mkdir -p "$TMPDIR"
case "$(findmnt -n -o FSTYPE -T "$TMPDIR")" in
    tmpfs|ramfs) echo "Disk-backed TMPDIR required" >&2; exit 1 ;;
esac
[[ $(id -u) != 0 ]]
work=$(mktemp -d "$TMPDIR/standalone.XXXXXXXX")
trap 'rm -rf -- "$work"' EXIT
cmake -S . -B "$work/build" -G Ninja -DCMAKE_BUILD_TYPE=Debug -DCMAKE_INSTALL_PREFIX=/usr
cmake --build "$work/build" -j1 --target hics-fm-fuse hics-fm-mtp hics-copy-owner
for name in app cli preview media; do
    cp --reflink=auto "${CARGO_TARGET_DIR:-target}/debug/hics-fm-$name" "$work/build/cargo/debug/"
done
cp --reflink=auto "${CARGO_TARGET_DIR:-target}/debug/hics-fm" "$work/build/cargo/debug/"
DESTDIR="$work/root" cmake --install "$work/build" --prefix /usr
copy_helper="$work/root/usr/libexec/hics-files/hics-fm-helper"
[[ -x "$copy_helper" && ! -u "$copy_helper" && ! -g "$copy_helper" ]]
python3 -B scripts/test-copy-owner-fd.py "$copy_helper"
bin="$work/root/usr/bin"
for name in app cli preview fuse mtp; do
    file="$bin/hics-fm-$name"
    [[ -x "$file" && ! -u "$file" && ! -g "$file" ]] || { echo "unexpected mode: $file" >&2; exit 1; }
done
mkdir "$work/home"
if HOME="$work/home" XDG_CONFIG_HOME="$work/home/config" XDG_STATE_HOME="$work/home/state" \
    unshare --user --map-root-user "$bin/hics-fm-app" --help >"$work/refusal" 2>&1; then
    echo "UID 0 was accepted" >&2
    exit 1
fi
grep -Fx 'HICS Files requires an unprivileged user session' "$work/refusal"
[[ -z $(find "$work/home" -mindepth 1 -print -quit) ]]
python3 -B scripts/gui-smoke.py --binary "$bin/hics-fm-app" --output "$work/frame.png" \
    --weston-prefix "$prefix" --standalone
echo "PASS five unprivileged install modes, isolated UID 0 refusal and ordinary native launch"
