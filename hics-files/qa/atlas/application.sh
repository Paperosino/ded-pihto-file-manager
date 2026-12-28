#!/usr/bin/env bash
set -euo pipefail
umask 077
cd "$(dirname "$0")/../.."
app=$(realpath -e "${1:?application binary}")
base=$(realpath -m "${2:?new private directory on disk}")
case "$(findmnt -no FSTYPE -T "$(dirname "$base")")" in tmpfs|ramfs|"") exit 1 ;; esac
mkdir "$base"
export TMPDIR="$base" HOME="$base/home" XDG_CONFIG_HOME="$base/config" XDG_CACHE_HOME="$base/cache"
export XDG_DATA_HOME="$base/data" XDG_STATE_HOME="$base/state" XDG_RUNTIME_DIR="$base/runtime"
mkdir "$HOME" "$XDG_RUNTIME_DIR"
read -ra flags <<<"$(pkg-config --cflags --libs Qt6Quick)"
qtgui=$(pkg-config --variable=includedir Qt6Gui)/QtGui/$(pkg-config --modversion Qt6Gui)/QtGui
g++ -I"$qtgui" -std=c++23 -Wall -Wextra -Werror -fPIC -shared qa/atlas/application.cpp qa/atlas/count.cpp -ldl -o "$base/probe.so" "${flags[@]}"
for pair in a:red b:blue next:lime; do
    magick -size 64x64 "xc:${pair#*:}" "PNG24:$base/${pair%:*}.png"
done
mv "$base"/{a,b}.png "$HOME/"
export QT_QPA_PLATFORM=offscreen QT_QUICK_BACKEND=rhi QSG_RENDER_LOOP=basic QSG_RHI_BACKEND=opengl
export LIBGL_ALWAYS_SOFTWARE=1 QT_FORCE_STDERR_LOGGING=1 DBUS_SESSION_BUS_ADDRESS="unix:path=$base/no-bus"
ulimit -c 0
cd "$HOME"
: >"$base/app.log"
timeout -k 3 40 env HICS_ATLAS_PROBE=1 LD_PRELOAD="$base/probe.so" "$app" >"$base/app.log" 2>&1 &
pid=$!
while kill -0 "$pid" 2>/dev/null; do
    if grep -q 'ATLAS_APP stage=1 images=2 samples=18' "$base/app.log"; then
        touch "$base/next.png"
        mv -T "$base/next.png" "$HOME/a.png"
        break
    fi
    sleep 0.1
done
wait "$pid"
for stage in 0 1 2; do
    grep "ATLAS_APP stage=$stage images=2 samples=18" "$base/app.log"
    test -s "$base/stage$stage.png"
done
test "$(grep -c '^ATLAS frame=' "$base/app.log")" -ge 10
grep 'ATLAS_WINDOW peak=' "$base/app.log"
if [[ ${3:-} == --budget ]]; then
    grep -Eq 'ATLAS_WINDOW peak=[1-4]$' "$base/app.log"
fi
