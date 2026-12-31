#!/usr/bin/env bash
# H19. APP OUT LANGUAGE mixed|changed|report|narrow|background|background-journal
set -euo pipefail
umask 077
app=$(realpath "$1")
base=$(realpath -m "$2")
mkdir "$base"
mkdir "$base"/{home,run,cache,config,data,state,storage}
chmod 1777 "$base/storage"
export TMPDIR="$base/run"
python3 -B scripts/view_profile.py "$base/config"
probe=qa/experience/copy-reveal.cpp
options=()
mkdir "$base"/{out,other}
if [[ $4 == background || $4 == background-journal ]]; then
    for ((i=0;i<512;i++)); do
        printf 'payload-%s' "$i" >"$base/home/$i.txt"
    done
    printf unavailable >"$base/home/denied.txt"
    chmod 000 "$base/home/denied.txt"
else
    for dir in home out other; do
        for name in a b; do printf "%s-%s" "$dir" "$name" >"$base/$dir/$name.txt"; done
    done
    printf home-c >"$base/home/c.txt"
fi
g++ -shared -fPIC -o "$base/probe.so" "$probe" $(pkg-config --cflags --libs Qt6Quick Qt6Test)
locale=en_US.UTF-8
if [[ ${3:-en} == ru ]]; then locale=ru_RU.UTF-8; fi
timeout 90 bwrap --die-with-parent --unshare-all --new-session --cap-drop ALL --ro-bind /usr /usr --ro-bind-try /var/cache/fontconfig /var/cache/fontconfig \
    --symlink usr/lib /lib --symlink usr/lib /lib64 --ro-bind /etc /etc --proc /proc --dev /dev \
    --ro-bind "$app" /app --ro-bind "$(dirname "$app")/hics-fm-preview" /hics-fm-preview \
    --ro-bind "$base/probe.so" /probe.so --bind "$base" /work \
    --bind "$base/storage" /var/tmp --bind "$base/storage" /tmp --chdir /work/home \
    /usr/bin/env -i HOME=/work/home XDG_STATE_HOME=/work/state \
    XDG_CACHE_HOME=/work/cache XDG_CONFIG_HOME=/work/config XDG_DATA_HOME=/work/data XDG_RUNTIME_DIR=/work/run TMPDIR=/work/run \
    DBUS_SESSION_BUS_ADDRESS=unix:path=/work/no-bus REVEAL_MODE="$4" QT_FORCE_STDERR_LOGGING=1 HICS_FM_UI_LANGUAGE="${3:-en}" PATH=/usr/bin LANG="$locale" QT_QPA_PLATFORM=offscreen QT_QUICK_BACKEND=software LD_PRELOAD=/probe.so "${options[@]}" /app \
    >"$base/preview.log" 2>&1 || { tail -30 "$base/preview.log" >&2; exit 1; }
if grep -E 'hics-fm-qml:|Ambiguous shortcut' "$base/preview.log" >&2; then
    exit 1
fi
grep "^PASS copy reveal" "$base/preview.log"
