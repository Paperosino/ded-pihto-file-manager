#!/usr/bin/env bash
# REQ-KBD-131, REQ-THM-154 keyboard-only quick view.
set -euo pipefail
umask 077
app=$(realpath "$1")
base=$(realpath -m "$2")
mkdir "$base"
mkdir "$base"/{home,run,cache,config,data,state,storage}
chmod 1777 "$base/storage"
export TMPDIR="$base/run"
if [[ ${3:-} == views-motion || ${3:-} == menu-motion || ${3:-} == flight-timing || ${3:-} == motion || ${3:-} == folder-motion ]]; then
    python3 -B scripts/view_profile.py "$base/config" --name-order
else
    python3 -B scripts/view_profile.py "$base/config"
fi
probe=qa/keyboard/preview.cpp
options=()
preload=/probe.so
if [[ ${3:-} == folder-source ]]; then
    probe=qa/keyboard/folder-preview.cpp
    cp qml/Hics/Files/{QuickView,FileView}.qml "$base/"
    mkdir "$base/home/folder" "$base/home/empty"
    touch "$base/home/folder/a" "$base/home/folder/b"
elif [[ ${3:-} == dialog-motion ]]; then
    probe=qa/keyboard/dialog-motion.cpp
    options+=(QT_FORCE_STDERR_LOGGING=1)
    touch "$base/home"/{a,b}.txt
elif [[ ${3:-} == tabs-motion ]]; then
    probe=qa/keyboard/tabs-motion.cpp
    options+=(QT_FORCE_STDERR_LOGGING=1)
    touch "$base/home/a"
elif [[ ${3:-} == search-motion ]]; then
    probe=qa/keyboard/search-motion.cpp
    options+=(QT_FORCE_STDERR_LOGGING=1)
    mkdir -p "$base/home/child/needle"
elif [[ ${3:-} == views-motion ]]; then
    probe=qa/keyboard/views-motion.cpp
    options+=(QT_FORCE_STDERR_LOGGING=1)
    touch "$base/home"/{a,b,c,d}.txt
elif [[ ${3:-} == folder-motion ]]; then
    probe=qa/keyboard/folder-motion.cpp
    mkdir -p "$base/home/A/B"
    mkdir "$base/home"/{00..59}
    touch "$base/home/A/file10.txt" "$base/home/A/B/leaf"
    cc -std=c11 -Wall -Wextra -Werror -fPIC -shared qa/listing-cancel/hold.c -o "$base/hold.so" -ldl
    preload=/work/hold.so:/probe.so
    options+=(HICS_FM_DISABLE_IO_URING=1 QT_FORCE_STDERR_LOGGING=1)
elif [[ ${3:-} == inspector-timing || ${3:-} == flight-timing || ${3:-} == motion || ${3:-} == menu-motion ]]; then
    probe=qa/keyboard/preview-motion.cpp
    if [[ $3 == inspector-timing ]]; then options+=(HICS_INSPECTOR_TIMING=1); fi
    if [[ $3 == flight-timing ]]; then options+=(HICS_FLIGHT_TIMING=1); fi
    if [[ -n ${HICS_UX_FRAMES:-} ]]; then options+=(QT_FORCE_STDERR_LOGGING=1); fi
    if [[ $3 == motion && ${HICS_RECORD_MORPH:-0} == 1 ]]; then
        options+=(HICS_RECORD_MORPH=1 QT_FORCE_STDERR_LOGGING=1)
    fi
    if [[ $3 == menu-motion ]]; then
        probe=qa/keyboard/menu-motion.cpp
        options+=(QT_FORCE_STDERR_LOGGING=1)
    fi
    printf %s Alpha >"$base/home/a.txt"
    printf %s Beta >"$base/home/b.txt"
elif [[ ${3:-} == commands ]]; then
    probe=qa/keyboard/commands.cpp
    printf 'keyboard-only source\n' > "$base/home/source.txt"
    mkdir -p "$base/data/Trash"/{files,info}
    printf 'discard me\n' > "$base/data/Trash/files/discard"
    printf '[Trash Info]\nPath=/work/home/discard\nDeletionDate=2025-01-01T00:00:00\n' \
        > "$base/data/Trash/info/discard.trashinfo"
    printf '\n[kbd]\nscheme = "dolphin"\n[kbd.bindings]\nfullscreen = ["Ctrl+Shift+Y"]\n' \
        >> "$base/config/hics-fm/config.toml"
elif [[ ${3:-} == history || ${3:-} == history-columns ]]; then
    probe=qa/keyboard/history.cpp
    mkdir -p "$base/home/a/b"
    touch "$base/home/a/b/leaf"
    if [[ $3 == history-columns ]]; then
        options+=(HICS_TEST_COLUMNS=1)
    fi
elif [[ ${3:-} == navigation-source || ${3:-} == navigation ]]; then
    probe=qa/keyboard/navigation-keys.cpp
    if [[ $3 == navigation-source ]]; then
        cp qml/Hics/Files/HicsFileManager.qml "$base/"
    fi
    mkdir "$base/home/child" "$base/gone"
    touch "$base/home/child/leaf" "$base/gone/sentinel"
else
    printf %s "Keyboard preview fixture" >"$base/home/sample.txt"
fi
g++ -shared -fPIC -o "$base/probe.so" "$probe" $(pkg-config --cflags --libs Qt6Quick Qt6Test)
display=()
platform=(QT_QPA_PLATFORM=offscreen QT_QUICK_BACKEND=software)
if [[ -n ${HICS_UX_FRAMES:-} ]]; then
    [[ -S "$XDG_RUNTIME_DIR/$WAYLAND_DISPLAY" ]]
    display+=(--ro-bind "$XDG_RUNTIME_DIR/$WAYLAND_DISPLAY" /work/run/display
              --ro-bind "$HICS_UX_FRAMES" /frames.so --ro-bind /sys /sys --dev-bind /dev/dri /dev/dri)
    for node in /dev/nvidia[0-9]* /dev/nvidiactl /dev/nvidia-modeset /dev/nvidia-uvm; do
        if [[ -c $node ]]; then display+=(--dev-bind "$node" "$node"); fi
    done
    platform=(QT_QPA_PLATFORM=wayland QT_FORCE_STDERR_LOGGING=1 WAYLAND_DISPLAY=display QSG_RHI_BACKEND=opengl
              HICS_FM_REDUCED_MOTION="${HICS_FM_REDUCED_MOTION:-0}")
    preload="/frames.so:$preload"
fi
timeout 90 bwrap --die-with-parent --unshare-all --new-session --ro-bind /usr /usr --ro-bind-try /var/cache/fontconfig /var/cache/fontconfig \
    --symlink usr/lib /lib --symlink usr/lib /lib64 --ro-bind /etc /etc --proc /proc --dev /dev \
    --ro-bind "$app" /app --ro-bind "$(dirname "$app")/hics-fm-preview" /hics-fm-preview \
    --ro-bind "$base/probe.so" /probe.so --bind "$base" /work \
    --bind "$base/storage" /var/tmp --bind "$base/storage" /tmp "${display[@]}" --chdir /work/home \
    /usr/bin/env -i HOME=/work/home XDG_STATE_HOME=/work/state \
    XDG_CACHE_HOME=/work/cache XDG_CONFIG_HOME=/work/config XDG_DATA_HOME=/work/data XDG_RUNTIME_DIR=/work/run TMPDIR=/work/run \
    PATH=/usr/bin LANG=en_US.UTF-8 "${platform[@]}" LD_PRELOAD="$preload" "${options[@]}" /app \
    >"$base/preview.log" 2>&1 || { tail -30 "$base/preview.log" >&2; exit 1; }
if grep -E 'hics-fm-qml:|Ambiguous shortcut' "$base/preview.log" >&2; then
    exit 1
fi
if [[ ${3:-} == navigation-source || ${3:-} == navigation ]]; then
    bash qa/keyboard/check-tab-recovery.sh "$base"
fi
case ${3:-} in
    dialog-motion) grep -Fx "PASS dialog motion menus properties ACL batch nested Escape focus" "$base/preview.log" ;;
    tabs-motion) grep -Fx "PASS tabs motion open cancel drag reorder close restore" "$base/preview.log" ;;
    search-motion) grep -Fx "PASS search motion filters results clear queued close reopen" "$base/preview.log" ;;
    views-motion) grep -Fx "PASS views motion five projections sorting zoom focus" "$base/preview.log" ;;
    menu-motion) grep -Fx "PASS menu motion pointer key list grid multi disabled rename" "$base/preview.log" ;;
    folder-motion) grep -Fx "PASS folder motion A/B delayed back twice cursor scroll selection focus" "$base/preview.log" ;;
    commands) python3 -B qa/keyboard/command_effects.py "$base" ;;
    history)
        grep -Fx "PASS history default cancel seek forward back focus" "$base/preview.log"
        grep -Fx "PASS application menu Ctrl+M F10 cancel Go forward back focus" "$base/preview.log"
        grep -Fx "PASS element help Ctrl+F1 address name focus" "$base/preview.log" ;;
    history-columns) grep -Fx "PASS history columns cancel seek forward back focus" "$base/preview.log" ;;
    navigation-source) grep "^PASS navigation source " "$base/preview.log" ;;
    navigation) grep "^PASS navigation packaged " "$base/preview.log" ;;
    *) grep "^PASS preview " "$base/preview.log" ;;
esac
