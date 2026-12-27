#!/usr/bin/env bash
# A private Desktop + Documents pair. Only the backend's user choice is scripted.
set -euo pipefail
binary=$(realpath "$1")
out=$(realpath -m "$2")
qa=$(realpath qa/portal)
umask 077
mkdir "$out"
cd "$out"
root=$(mktemp -d "$out/install-XXXXXXXX")
trap 'rm -rf -- "$root"' EXIT
cd "$root"
mkdir home run data state config cache portals
env=(env -i HOME="$root/home" PATH=/usr/bin LANG=ru_RU.UTF-8 XDG_RUNTIME_DIR="$root/run"
     XDG_CONFIG_HOME="$root/config" XDG_CACHE_HOME="$root/cache" XDG_DATA_HOME="$root/data"
     XDG_STATE_HOME="$root/state" TMPDIR="$root/run" FLATPAK_USER_DIR="$root/user")
"${env[@]}" bash "$qa/package-test.sh" "$binary" "$qa" frontend >"$out/install.log"
mkdir -p data/applications
printf '[Desktop Entry]\nType=Application\nName=HICS Files\nExec=/bin/false\n' >data/applications/org.hics.Files.desktop
printf '[preferred]\ndefault=fixture\n' >portals/portals.conf
printf '[portal]\nDBusName=org.freedesktop.impl.portal.desktop.fixture\nInterfaces=org.freedesktop.impl.portal.FileChooser;org.freedesktop.impl.portal.AppChooser;\n' >portals/fixture.portal
timeout -k 5 65 unshare --user --map-current-user --mount --propagation private --keep-caps "${env[@]}" XDG_DESKTOP_PORTAL_DIR="$root/portals" bash -ec '
    # Flatpak fixes the in-sandbox document mount at /run/user/UID/doc.
    # Overlay the runtime only inside this private mount namespace.
    export XDG_RUNTIME_DIR="/run/user/$(id -u)"
    mount --bind "$PWD/run" "$XDG_RUNTIME_DIR"
    exec dbus-run-session -- python3 -B "$1/frontend.py"
' _ "$qa"
cp home/.var/app/org.hics.Files/data/markers/{file,directory}.png "$out/"
echo 'PASS Flatpak desktop FileChooser file and directory'
