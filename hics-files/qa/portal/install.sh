#!/usr/bin/env bash
# Stage the just-built candidate without installing it on the machine.
set -euo pipefail
binary=$(realpath "$1")
base=$(realpath -m "$2")
umask 022
mkdir "$base"
cmake -S . -B "$base/build" -G Ninja -DCMAKE_BUILD_TYPE=Debug -DCMAKE_INSTALL_PREFIX=/usr
cmake --build "$base/build" --target hics-fm-fuse hics-fm-mtp --parallel 2
for name in hics-fm{,-cli,-app,-media,-preview}; do
    cp --reflink=auto "$(dirname "$binary")/$name" "$base/build/cargo/debug/$name"
done
DESTDIR="$base/root" PREFIX=/usr BUILD_DIR="$base/build" ./install.sh --install-only
bin=$base/root/usr/bin
desktop-file-validate "$base/root/usr/share/applications/org.hics.Files.desktop"
for name in hics-fm{,-cli,-app,-media,-preview,-fuse,-mtp}; do
    [[ -x "$bin/$name" && ! -u "$bin/$name" && ! -g "$bin/$name" ]]
done
cmp "$binary" "$bin/hics-fm-app"
mkdir "$base/home"
HOME="$base/home" XDG_STATE_HOME="$base/home/state" "$bin/hics-fm-app" --diagnose > "$base/diagnostic"
grep -q 'HICS Files diagnostic' "$base/diagnostic"
HICS_FM_SMOKE_VIEWS=1 python3 -B scripts/gui-smoke.py --binary "$bin/hics-fm-app" --output "$base/installed.png"
echo 'PASS staged native application desktop and seven executables'
