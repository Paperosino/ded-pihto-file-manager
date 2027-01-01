#!/usr/bin/env bash
set -euo pipefail
umask 077
app=$(realpath "$1")
out=$(realpath -m "$2")
qa=$(realpath qa/portal)
desktop=${HICS_QA_DESKTOP_ROOT:-/usr}
mkdir "$out"
mkdir "$out"/{home,run,config,cache,data,state,portals}
python3 -B scripts/view_profile.py "$out/config"
printf '<labwc_config><keyboard><default/></keyboard></labwc_config>\n' >"$out/config/rc.xml"
printf '[preferred]\ndefault=hicsfiles\n' >"$out/portals/portals.conf"
cp data/hicsfiles.portal "$out/portals/"
g++ -std=c++20 -shared -fPIC "$qa/parent-driver.cpp" -o "$out/driver.so" $(pkg-config --cflags --libs Qt6Quick Qt6Test)
xml=${HICS_WLR_XML:-/usr/share/wlr-protocols/unstable/wlr-virtual-pointer-unstable-v1.xml}
wayland-scanner client-header "$xml" "$out/pointer.h"
wayland-scanner private-code "$xml" "$out/pointer.c"
cc -I"$out" "$qa/parent-pointer.c" "$out/pointer.c" -lwayland-client -o "$out/pointer"
timeout -k 5 90 unshare --user --map-current-user --mount --propagation private --keep-caps env -i \
    HICS_WTYPE="${HICS_WTYPE:-/usr/bin/wtype}" GTK_A11Y=none PATH=/usr/bin LANG=C.UTF-8 PROVIDER_OUT="$out" HOME="$out/home" TMPDIR="$out/run" \
    XDG_CONFIG_HOME="$out/config" XDG_DATA_HOME="$out/data" XDG_CACHE_HOME="$out/cache" \
    XDG_STATE_HOME="$out/state" XDG_DESKTOP_PORTAL_DIR="$out/portals" WAYLAND_DISPLAY=wayland-0 \
    GDK_BACKEND=wayland GSK_RENDERER=cairo bash -ec '
    export XDG_RUNTIME_DIR="/run/user/$(id -u)"
    mount --bind "$PROVIDER_OUT/run" "$XDG_RUNTIME_DIR"
    exec dbus-run-session -- python3 -B "$1/parent.py" "$2" "$3"
' _ "$qa" "$app" "$desktop" 2>"$out/session.log"
test "$(grep -c 'zxdg_imported_v2.*set_parent_of' "$out/session.log")" -eq 7
grep -q 'zxdg_imported_v2.*destroyed()' "$out/session.log"
echo "PASS seven Wayland parent links and revocation"
