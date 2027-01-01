#!/usr/bin/env bash
# Install an unrelated GIO client only in a clean, private Flatpak profile.
set -euo pipefail
driver_flags=()
case ${3-} in
    --keyboard) driver_flags=(-DKEYBOARD_ONLY) ;;
    "") ;;
    *) echo "expected optional --keyboard" >&2; exit 2 ;;
esac
binary=$(realpath "$1")
out=$(realpath -m "$2")
qa=$(realpath qa/portal)
umask 077
mkdir "$out"
cd "$out"
root=$(mktemp -d "$out/provider-XXXXXXXX")
trap 'rm -rf -- "$root"' EXIT
cd "$root"
mkdir home run data state config cache portals stage stage/files stage/files/bin data/applications
export TMPDIR="$root/run"
g++ -std=c++17 "${driver_flags[@]}" -fPIC -shared "$qa/provider.cpp" -o driver.so $(pkg-config --cflags --libs Qt6Quick Qt6Test)
g++ -std=c++17 -DCLIENT "$qa/provider.cpp" -o stage/files/bin/choose $(pkg-config --cflags --libs gio-2.0)
env=(env -i HOME="$root/home" PATH=/usr/bin LANG=ru_RU.UTF-8 XDG_RUNTIME_DIR="$root/run"
     XDG_CONFIG_HOME="$root/config" XDG_CACHE_HOME="$root/cache" XDG_DATA_HOME="$root/data"
     XDG_STATE_HOME="$root/state" TMPDIR="$root/run" FLATPAK_USER_DIR="$root/user")
app=org.example.PortalClient
cat >stage/metadata <<END
[Application]
name=$app
runtime=org.freedesktop.Platform/$(flatpak --default-arch)/26.08
sdk=org.freedesktop.Sdk/$(flatpak --default-arch)/26.08
command=choose
END
{
    "${env[@]}" flatpak build-finish --no-exports stage
    "${env[@]}" flatpak build-export repo stage
    "${env[@]}" flatpak install --user --no-deps --no-related --noninteractive "$root/repo" "$app"
    cmp stage/files/bin/choose "$("${env[@]}" flatpak info --user --show-location "$app")/files/bin/choose"
} >"$out/install.log"
printf '[Desktop Entry]\nType=Application\nName=Independent client\nExec=/bin/false\n' >data/applications/"$app".desktop
printf '[preferred]\ndefault=hicsfiles\n' >portals/portals.conf
cp "$qa/../../data/hicsfiles.portal" portals/
timeout -k 5 80 unshare --user --map-current-user --mount --propagation private --keep-caps "${env[@]}" XDG_DESKTOP_PORTAL_DIR="$root/portals" bash -ec '
    # Only the private namespace gets a bind over the document runtime.
    export XDG_RUNTIME_DIR="/run/user/$(id -u)"
    mount --bind "$PWD/run" "$XDG_RUNTIME_DIR"
    exec dbus-run-session -- python3 -B "$1/provider.py" "$2" "$3"
' _ "$qa" "$binary" "$out"
for frame in choices folders batch png jpeg file directory cancel save multiple; do test -s "$out/$frame.png"; done
echo 'PASS HICS provider external Flatpak open directory cancel'
if (( ${#driver_flags[@]} )); then
    echo 'PASS external Flatpak keyboard file directory cancel save multiple'
fi
