# Sourced by footer.sh. Each server and its sockets belong to one temporary profile.
desktop_root=${HICS_QA_DESKTOP_ROOT:-/usr}
mkdir "$base/home/album"
printf test > "$base/home/keep.txt"
mkdir -p "$base"/desktop-{home,config,cache,data,state}
desktop_env=(HOME="$base/desktop-home" XDG_RUNTIME_DIR="$base/run"
    XDG_CONFIG_HOME="$base/desktop-config" XDG_CACHE_HOME="$base/desktop-cache"
    XDG_DATA_HOME="$base/desktop-data" XDG_STATE_HOME="$base/desktop-state"
    LD_LIBRARY_PATH="$desktop_root/lib" TMPDIR="$base/run" PATH=/usr/bin LANG=C.UTF-8)
if [[ $3 == qt-labwc || $3 == document ]]; then
    printf '<labwc_config/>\n' >"$base/desktop-config/rc.xml"
    env -i "${desktop_env[@]}" WLR_BACKENDS=headless WLR_HEADLESS_OUTPUTS=1 WLR_RENDERER=pixman \
        "$desktop_root/bin/labwc" -C "$base/desktop-config" -c "$base/desktop-config/rc.xml" \
        >"$base/server.log" 2>&1 9>&- &
    desktop_pid=$!
else
    weston=${HICS_QA_WESTON_ROOT:-/usr}
    modules=""
    for path in "$weston"/lib/{libweston-*,weston}/*.so; do
        modules+="${path##*/}=$path;"
    done
    env -i "${desktop_env[@]}" LD_LIBRARY_PATH="$weston/lib:$weston/lib/weston" \
        WESTON_MODULE_MAP="${modules%;}" "$weston/bin/weston" --no-config -B headless --fake-seat --renderer=pixman --idle-time=0 \
        --shell=kiosk-shell.so --width=1600 --height=960 --socket=wayland-0 \
        >"$base/server.log" 2>&1 9>&- &
    desktop_pid=$!
fi
options+=(QT_QPA_PLATFORM=wayland WAYLAND_DISPLAY=wayland-0 QT_WAYLAND_DISABLE_WINDOWDECORATION=1)
trap 'kill "$desktop_pid" 2>/dev/null || true; wait "$desktop_pid" || true' EXIT
for _ in {1..120}; do
    kill -0 "$desktop_pid" 2>/dev/null || { tail "$base/server.log"; exit 1; }
    if [[ -S "$base/run/wayland-0" ]]; then break; fi
    sleep .05
done
test -S "$base/run/wayland-0"
if [[ $3 != document ]]; then modes+=("$3-restart"); fi
