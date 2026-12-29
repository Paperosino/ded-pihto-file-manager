#!/usr/bin/env bash
# Same two solid PNGs and OpenGL profile as qa/atlas/application.sh.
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
python3 -B scripts/view_profile.py "$XDG_CONFIG_HOME"
for pair in a:red b:blue next:lime; do
    magick -size 64x64 "xc:${pair#*:}" -strip -define png:compression-level=0 "PNG24:$base/${pair%:*}.png"
done
cp "$base"/{a,b}.png "$HOME/"
test "$(stat -c %s "$HOME/a.png")" = "$(stat -c %s "$base/next.png")"
stat -c '%d %i %s %y' "$HOME/a.png" >"$base/before.stat"
g++ -std=c++23 -Wall -Wextra -Werror -fPIC -shared qa/keyboard/refresh-thumbnails.cpp \
    -o "$base/probe.so" $(pkg-config --cflags --libs Qt6Quick Qt6Test)
export QT_QPA_PLATFORM=offscreen QT_QUICK_BACKEND=rhi QSG_RENDER_LOOP=basic QSG_RHI_BACKEND=opengl
export LIBGL_ALWAYS_SOFTWARE=1 QT_FORCE_STDERR_LOGGING=1 DBUS_SESSION_BUS_ADDRESS="unix:path=$base/no-bus"
ulimit -c 0
observer="$PWD/qa/keyboard/refresh-thumbnails.py"
stat -c '%d %i %s %y %z' "$HOME/b.png" >"$base/control.stat"
cd "$HOME"
trap 'tail -30 "$base/app.log" >&2' ERR
timeout -k 3 55 strace -ff -ttt -xx -s 256 -o "$base/decode" \
    -e trace=execve,read,pread64,write -E HICS_REFRESH_PROBE=1 -E LD_PRELOAD="$base/probe.so" \
    "$app" >"$base/app.log" 2>&1 &
pid=$!
status=0
python3 -B "$observer" --wait "$base" &
observer_pid=$!
wait "$pid" || status=1
touch "$base/finished"
wait "$observer_pid" || status=1
test "$status" = 0
python3 -B "$observer" "$base"
stat -c '%d %i %s %y %z' b.png | cmp "$base/control.stat" -
if grep -E 'hics-fm-qml:|Ambiguous shortcut|QSignalSpy:' "$base/app.log" >&2; then exit 1; fi
test "$(grep -Fxc 'PASS Ctrl+Alt+R pixels=18 same-inode-size-mtime no-rename' "$base/app.log")" = 1
for image in before stale after; do test -s "$base/$image.png"; done
stat -c '%d %i %s %y' a.png >"$base/after.stat"
cmp "$base/before.stat" "$base/after.stat"
cmp a.png "$base/next.png"
cmp b.png "$base/b.png"
echo "PASS refresh visible thumbnails with Ctrl+Alt+R"
