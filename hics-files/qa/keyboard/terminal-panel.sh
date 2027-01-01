#!/usr/bin/env bash
# REQ-KBD-001 §13 #71/#72. Run under the coordinator's qa.lock.
set -euo pipefail
umask 077
app=$(realpath "$1")
base=$(realpath -m "$2")
route=$3
display=()
programs=/usr/bin
case "$route" in
    panel|exit|unbound|link)
        if [[ -z ${4:-} && -n ${HICS_FM_QMLTERM_ROOT:-} ]]; then
            set -- "$1" "$2" "$3" "$HICS_FM_QMLTERM_ROOT"
        fi
        if [[ -n ${4:-} ]]; then
            module=$(realpath -e "$4/QMLTermWidget")
            test -s "$module/qmldir" && test -s "$module/libqmltermwidget.so" || exit 2
            display=(--ro-bind "$module" /imports/QMLTermWidget)
        fi
        ;;
    missing)
        # A system-wide pacman installation otherwise supplies the plugin.
        if [[ -d /usr/lib/qt6/qml/QMLTermWidget ]]; then
            display=(--tmpfs /usr/lib/qt6/qml/QMLTermWidget)
        fi
        ;;
    external|external-alt)
        [[ -S "$4" && -x /usr/bin/kitty ]] || { echo "need isolated QA Wayland socket and kitty" >&2; exit 2; }
        display=(--ro-bind "$4" /work/run/wayland-qa)
        ;;
    *) exit 2 ;;
esac
case "$(findmnt -n -T "$(dirname "$base")" -o FSTYPE)" in
    ""|tmpfs|ramfs) exit 2 ;;
esac
mkdir "$base"
mkdir "$base"/{home,run,storage,config,state,data,cache}
mkdir "$base/home/target #71" "$base/config/kitty"
touch "$base/home/target #71/inside"
if [[ $route == external-alt ]]; then
    # ShellBridge picks the first available terminal in PATH. Expose only Kitty.
    mkdir "$base/bin"
    ln -s /usr/bin/kitty "$base/bin/kitty"
    programs=/work/bin
    printf 'Alt+T target\n' > "$base/home/target #71/inside"
fi
chmod 1777 "$base/storage"
export TMPDIR="$base/run"
python3 -B scripts/view_profile.py "$base/config"
if [[ $route == unbound ]]; then
    printf '\n[kbd.disabled]\nterminalPanel = true\n' >> "$base/config/hics-fm/config.toml"
fi
cat > "$base/config/kitty/kitty.conf" <<'EOF'
linux_display_server wayland
shell_integration disabled
shell /work/shell
EOF
cat > "$base/shell" <<'EOF'
#!/usr/bin/bash
set -eu
export PATH=/usr/bin
touch /work/launched
[[ -t 0 && -t 1 ]]
if [[ $ROUTE == external || $ROUTE == external-alt ]]; then
    [[ $(<"/proc/$PPID/comm") == kitty ]]
    if [[ $ROUTE == external-alt ]]; then
        cat ./inside >> /work/pty-read
    fi
    echo "$PPID" > /work/kitty.pid
    pwd -P > /work/external.cwd
    exit 0
fi
exec /usr/bin/bash --noprofile --rcfile /work/rc -i
EOF
chmod 700 "$base/shell"
cat > "$base/rc" <<'EOF'
proof() {
    first=$BASHPID
    printf '\033[41;97mDPFM 71\033[42;30m READY \033[0m\n'
    pwd -P > /work/typed.cwd
}
again() { [[ ${first:-} == "$BASHPID" ]] && pwd -P > /work/resumed.cwd; }
if [[ $ROUTE == exit || $ROUTE == unbound ]]; then
    crash() { kill -KILL "$BASHPID"; }
    printf '%s\n' "$BASHPID" > /work/current.pid
    pwd -P > "/work/$BASHPID.cwd"
fi
pwd -P > /work/start.cwd
EOF
g++ -std=c++17 -shared -fPIC -o "$base/probe.so" qa/keyboard/terminal-panel.cpp $(pkg-config --cflags --libs Qt6Quick Qt6Test)
sha256sum "$app" "$base/probe.so" "$base/shell" "$base/rc" > "$base/inputs.sha256"
if [[ -n ${module:-} ]]; then
    sha256sum "$module/qmldir" "$module/libqmltermwidget.so" >> "$base/inputs.sha256"
fi
timeout 45 bwrap --die-with-parent --unshare-all --new-session --ro-bind /usr /usr --ro-bind-try /var/cache/fontconfig /var/cache/fontconfig \
    --symlink usr/lib /lib --symlink usr/lib /lib64 --ro-bind /etc /etc --proc /proc --dev /dev \
    --ro-bind "$app" /app --ro-bind "$base/probe.so" /probe.so --bind "$base" /work "${display[@]}" \
    --bind "$base/storage" /var/tmp --bind "$base/storage" /tmp --chdir /work/home \
    /usr/bin/env -i HOME=/work/home XDG_STATE_HOME=/work/state SHELL=/work/shell ROUTE="$route" \
    XDG_CACHE_HOME=/work/cache XDG_CONFIG_HOME=/work/config XDG_DATA_HOME=/work/data XDG_RUNTIME_DIR=/work/run TMPDIR=/work/run \
    WAYLAND_DISPLAY=wayland-qa LIBGL_ALWAYS_SOFTWARE=1 PATH="$programs" LANG=en_US.UTF-8 \
    QML_IMPORT_PATH=/imports QT_QPA_PLATFORM=offscreen QT_QUICK_BACKEND=software LD_PRELOAD=/probe.so /app 9>&- \
    >"$base/probe.log" 2>&1 || { tail -20 "$base/probe.log" >&2; exit 1; }
if grep -E 'hics-fm-qml:|Ambiguous shortcut' "$base/probe.log" >&2; then exit 1; fi
sha256sum --quiet -c "$base/inputs.sha256"
test "$(grep -Fxc "PASS terminal $route" "$base/probe.log")" = 1
if [[ $route == missing ]]; then
    [[ -s "$base/missing.png" && ! -e "$base/launched" ]] || exit 1
elif [[ $route == external-alt ]]; then
    printf 'Alt+T target\n' | cmp - "$base/pty-read"
    printf '/work/home/target #71\n' | cmp - "$base/external.cwd"
elif [[ $route == panel ]]; then
    test -s "$base/panel.png" && test -s "$base/closed.png" || exit 1
    printf '%s\n' '/work/home/target #71' | cmp - "$base/start.cwd"
    cmp "$base/start.cwd" "$base/typed.cwd"
    cmp "$base/start.cwd" "$base/resumed.cwd"
fi
if [[ $route == panel ]]; then
    echo "PASS terminal panel visible-output cwd same-shell focus"
else
    echo "PASS terminal $route"
fi
