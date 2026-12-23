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
cp "$binary" stage/files/bin/
cp -r /usr/lib/qt6/qml stage/files/
cp /usr/lib/qt6/plugins/platforms/libqoffscreen.so stage/files/plugins/platforms/
g++ -std=c++17 -shared -fPIC "$qa/driver.cpp" -o stage/files/lib/driver.so $(pkg-config --cflags --libs Qt6Quick Qt6Test)
# Keep libc and the dynamic loader from the runtime.
ldd "$binary" stage/files/lib/driver.so stage/files/plugins/platforms/*.so \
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
echo 'PASS Flatpak installed exact binary'
timeout -k 5 60 dbus-run-session -- bash -ec '
 /usr/lib/xdg-document-portal &
 pid=$!
 trap "kill $pid || true; wait $pid || true" EXIT
 gdbus wait --session -t 8 org.freedesktop.portal.Documents
 export DOCUMENT_BUS="$DBUS_SESSION_BUS_ADDRESS"
 python3 -B "$1/mock.py" org.hics.Files
' _ "$qa"
