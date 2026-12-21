#!/usr/bin/env bash
set -euo pipefail
binary=$(realpath "$1")
base=$(realpath -m "$2")
umask 077
mkdir "$base"
g++ -shared -fPIC -o "$base/probe.so" qa/archive-drag/probe.cpp $(pkg-config --cflags --libs Qt6Quick Qt6Test)
for outcome in external cancel copy; do
    profile="$base/$outcome"
    mkdir -p "$profile"/{home,run,config,cache}
    root="$profile/cache/hics-fm-app/archive-exports"
    mkdir -p "$root/offer-0000000000000000"
    touch -d '2 hours ago' "$root/offer-0000000000000000"
    if [[ $outcome == cancel ]]; then
        mv "$base/saved" "$root/offer-1111111111111111"
        touch -d '2 hours ago' "$root/offer-1111111111111111"
    fi
    mkdir -p "$profile/data/applications"
    printf '%s\n' '[Desktop Entry]' 'Name=Archive test viewer' 'Type=Application' 'Exec=/usr/bin/false %f' 'MimeType=text/plain;' >"$profile/data/applications/fixture.desktop"
    printf '%s\n' '[Added Associations]' 'text/plain=fixture.desktop;' >"$profile/config/mimeapps.list"
    (
        cd "$profile/home"
        python3 - <<'PY'
import zipfile
with zipfile.ZipFile("fixture.zip","w",zipfile.ZIP_DEFLATED) as z:
    for i in range(100):
        z.writestr(f"member #{i:03}.txt",f"verified-{i}")
PY
        timeout 25 env -i HOME="$PWD" D="$profile" CASE="$outcome" XDG_CONFIG_HOME="$profile/config" \
            DBUS_SESSION_BUS_ADDRESS="unix:path=$profile/none" XDG_DATA_HOME="$profile/data" XDG_CACHE_HOME="$profile/cache" XDG_RUNTIME_DIR="$profile/run" TMPDIR="$profile/run" PATH=/usr/bin LANG=ru_RU.UTF-8 \
            QT_QPA_PLATFORM=offscreen QT_QUICK_BACKEND=software LD_PRELOAD="$base/probe.so" "$binary"
    )
    test ! -e "$root/offer-0000000000000000"
    if [[ $outcome == external ]]; then
        files=("$root"/offer-*/*.txt)
        test "${#files[@]}" = 1
        test "$(cat "${files[0]}")" = verified-0
        # A new application instance must sweep the expired external copy.
        mv "${files[0]%/*}" "$base/saved"
    elif [[ $outcome == cancel ]]; then
        test ! -e "$root/offer-1111111111111111"
    fi
done
