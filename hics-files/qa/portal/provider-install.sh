#!/usr/bin/env bash
# Stage just the optional service pair, never change the user's desktop.
set -euo pipefail
binary=$(realpath "$1")
out=$(realpath -m "$2")
umask 077
mkdir "$out"
export TMPDIR="$out"
trap 'rm -rf -- "$out/build" "$out/stage"' EXIT
for enabled in OFF ON; do
    cmake -S . -B "$out/build" -G Ninja -DCMAKE_INSTALL_PREFIX="/opt/Files QA" \
        -DHICS_INSTALL_FILECHOOSER="$enabled" >"$out/configure-$enabled.log"
    DESTDIR="$out/stage" cmake --install "$out/build" --component FileChooser
    share="$out/stage/opt/Files QA/share"
    if [[ $enabled == OFF ]]; then
        test ! -e "$share"
    fi
done
cmp data/hicsfiles.portal "$share/xdg-desktop-portal/portals/hicsfiles.portal"
name=org.freedesktop.impl.portal.desktop.hicsfiles
file="$share/dbus-1/services/$name.service"
grep -Fx "Name=$name" "$file"
grep -Fx 'Exec=/usr/bin/env HICS_FM_PORTAL_PROVIDER=1 "/opt/Files QA/bin/hics-fm-app"' "$file"
grep -Fx "DBusName=$name" data/hicsfiles.portal
grep -Fx 'Interfaces=org.freedesktop.impl.portal.FileChooser;' data/hicsfiles.portal
echo 'PASS optional FileChooser service installation'
prefix="$out/Service Files"
cmake -S . -B "$out/build" -DCMAKE_INSTALL_PREFIX="$prefix" >"$out/activation.log"
cmake --install "$out/build" --component FileChooser
mkdir "$prefix/bin" "$out"/{home,run,config,cache,state}
ln -s "$binary" "$prefix/bin/hics-fm-app"
python3 -B scripts/view_profile.py "$out/config"
env -i HOME="$out/home" TMPDIR="$out" PATH=/usr/bin LANG=ru_RU.UTF-8 \
    XDG_RUNTIME_DIR="$out/run" XDG_CONFIG_HOME="$out/config" XDG_DATA_HOME="$prefix/share" \
    XDG_CACHE_HOME="$out/cache" XDG_STATE_HOME="$out/state" \
    QT_QPA_PLATFORM=offscreen QT_QUICK_BACKEND=software \
    python3 -B qa/portal/provider-activation.py "$binary"
rm -- "$prefix/bin/hics-fm-app"
