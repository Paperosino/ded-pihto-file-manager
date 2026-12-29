#!/usr/bin/env bash
set -euo pipefail
[[ "$FLATPAK_USER_DIR" == "$PWD/user" && "$HOME" == "$PWD/home" && ! -e user ]]
binary=$1
qa=$2
app=org.hics.Files
arch=$(flatpak --default-arch)
flatpak info --system org.freedesktop.Platform//26.08 >/dev/null
mkdir -p stage/files/{bin,lib,plugins/platforms}
cat >stage/metadata <<END
[Application]
name=$app
runtime=org.freedesktop.Platform/$arch/26.08
sdk=org.freedesktop.Sdk/$arch/26.08
command=hics-fm-app
END
helper=$(dirname "$binary")/hics-fm-cli
cp "$helper" stage/files/bin/
cp "$binary" stage/files/bin/
cp -r /usr/lib/qt6/qml stage/files/
cp /usr/lib/qt6/plugins/platforms/libqoffscreen.so stage/files/plugins/platforms/
driver=driver.cpp
if [[ ${3:-} == keyboard ]]; then driver=documents-keys.cpp; fi
g++ -std=c++17 -shared -fPIC "$qa/$driver" -o stage/files/lib/driver.so $(pkg-config --cflags --libs Qt6Quick Qt6Test)
g++ -std=c++17 -shared -fPIC "$qa/trash.cpp" -o stage/files/lib/trash-driver.so $(pkg-config --cflags --libs Qt6Quick Qt6Test)
if [[ ${3:-} == nightly ]]; then
    cp -L /usr/lib/qt6/plugins/platforms/libqwayland.so stage/files/plugins/platforms/
    cp -r /usr/lib/qt6/plugins/wayland* stage/files/plugins/
fi
# Keep libc and the dynamic loader from the runtime.
ldd "$binary" "$helper" stage/files/lib/driver.so $(find stage/files/plugins -name '*.so') \
    $(find stage/files/qml/{QtQuick,QtQml,QtMultimedia,Qt5Compat} -name '*.so') |
    awk '$2=="=>" && $3~/^\// {print $3}' | sort -u >libs
while read -r lib; do
    case ${lib##*/} in libc.so.*|libm.so.*|libdl.so.*|libpthread.so.*|librt.so.*|libresolv.so.*) continue;; esac
    cp -L "$lib" stage/files/lib/
done <libs
flatpak build-finish --no-exports stage
flatpak build-export repo stage
flatpak install --user --no-deps --no-related --noninteractive "$PWD/repo" "$app"
test "$(flatpak info --user --show-location "$app")" = "$PWD/user/app/$app/$arch/master/$(flatpak info --user --show-commit "$app")"
cmp "$binary" "$(flatpak info --user --show-location "$app")/files/bin/hics-fm-app"
cmp "$helper" "$(flatpak info --user --show-location "$app")/files/bin/hics-fm-cli"
echo 'PASS Flatpak installed exact binary'
if [[ ${3:-} == nightly || ${3:-} == frontend ]]; then exit 0; fi
timeout -k 5 60 dbus-run-session -- bash -ec '
 /usr/lib/xdg-document-portal &
 pid=$!
 trap "kill $pid || true; wait $pid || true" EXIT
 gdbus wait --session -t 8 org.freedesktop.portal.Documents
 export DOCUMENT_BUS="$DBUS_SESSION_BUS_ADDRESS"
 python3 -B "$1/mock.py" org.hics.Files
' _ "$qa"

if [[ ${3:-} == keyboard ]]; then exit 0; fi
profile="$HOME/.var/app/$app/data"
mkdir -p "$profile/Trash/"{files,info}
trap 'chmod 700 "$profile/Trash/info"' EXIT
chmod 500 "$profile/Trash/info"
for mode in empty hidden; do
    folder="$profile/$mode-case"
    mkdir "$folder"
    if [[ $mode == hidden ]]; then printf private >"$folder/.hidden"; fi
    name="$mode.txt"
    printf 'flatpak payload' >"$folder/$name"
    dest="$XDG_DATA_HOME/Trash"
    mkdir -p "$dest"/{files,info}
    printf keep >"$dest/files/$name"
    printf reserved >"$dest/info/$name.trashinfo"
    identity=$(stat -c '%d:%i' "$folder/$name")
    timeout -k 3 35 dbus-run-session -- flatpak run --user \
        --env=LD_PRELOAD=/app/lib/trash-driver.so --env=QT_QPA_PLATFORM=offscreen \
        --env=QT_QUICK_BACKEND=software --env=QML_IMPORT_PATH=/app/qml --env=QT_PLUGIN_PATH=/app/plugins \
        --env=FRAME="$profile/markers/$mode.png" --env=CASE="$mode" --env=TRASH_FOLDER="$folder" "$app"
    test ! -e "$folder/$name"
    test "$(cat "$dest/files/$name")" = keep
    test "$(cat "$dest/info/$name.trashinfo")" = reserved
    info=$(grep -Fxl "Path=$folder/$name" "$dest"/info/*.trashinfo)
    payload="$dest/files/$(basename "$info" .trashinfo)"
    test "$identity" = "$(stat -c '%d:%i' "$payload")"
    test "$(cat "$payload")" = 'flatpak payload'
    test -s "$profile/markers/$mode.png"
    if [[ $mode == hidden ]]; then test "$(cat "$folder/.hidden")" = private; fi
    echo "PASS Flatpak TrashFile $mode"
done
