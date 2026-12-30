#!/usr/bin/env bash
# REQ-KBD-001. Independent profiles for the two input paths.
set -euo pipefail
umask 077
[[ $# == 2 ]] || exit 2
app=$(realpath -e "$1")
preview=$(realpath -e "$(dirname "$app")/hics-fm-preview")
base=$(realpath -m "$2")
case "$(findmnt -n -T "$(dirname "$base")" -o FSTYPE)" in
    ""|tmpfs|ramfs) echo "need disk-backed output parent" >&2; exit 1 ;;
esac
mkdir "$base"
export TMPDIR="$base"
g++ -std=c++17 -shared -fPIC -o "$base/probe.so" qa/keyboard/row-uri.cpp $(pkg-config --cflags --libs Qt6Quick Qt6Test)
sha256sum "$app" "$preview" "$base/probe.so" > "$base/inputs.sha256"
for mode in list-keys tree-keys list-pointer tree-pointer; do
    root="$base/$mode"
    mkdir "$root" "$root"/{home,run,cache,config,data,state,storage}
    chmod 1777 "$root/storage"
    python3 -B scripts/view_profile.py "$root/config" --name-order
    mkdir -p "$root/home/"{box,a/box}
    printf root > "$root/home/same.txt"
    printf nested > "$root/home/a/same.txt"
    touch "$root/home/box/root-only" "$root/home/a/box/nested-only"
    timeout 90 bwrap --die-with-parent --unshare-all --new-session --ro-bind /usr /usr --ro-bind-try /var/cache/fontconfig /var/cache/fontconfig \
        --symlink usr/lib /lib --symlink usr/lib /lib64 --ro-bind /etc /etc --proc /proc --dev /dev \
        --ro-bind "$app" /app --ro-bind "$preview" /hics-fm-preview --ro-bind "$base/probe.so" /probe.so --bind "$root" /work \
        --bind "$root/storage" /var/tmp --bind "$root/storage" /tmp --chdir /work/home \
        /usr/bin/env -i HOME=/work/home ROW_CASE="$mode" XDG_STATE_HOME=/work/state \
        XDG_CACHE_HOME=/work/cache XDG_CONFIG_HOME=/work/config XDG_DATA_HOME=/work/data XDG_RUNTIME_DIR=/work/run TMPDIR=/work/run \
        PATH=/usr/bin LANG=en_US.UTF-8 TZ=UTC HICS_FM_UI_LANGUAGE=en QT_QPA_PLATFORM=offscreen QT_QUICK_BACKEND=software LD_PRELOAD=/probe.so /app 9>&- \
        >"$root/row-uri.log" 2>&1 || { echo "row-uri exited $?" >&2; tail -30 "$root/row-uri.log" >&2; exit 1; }
    if grep -E 'hics-fm-qml:|Ambiguous shortcut' "$root/row-uri.log" >&2; then
        exit 1
    fi
    marker="PASS row-uri $mode"
    [[ $(grep -c '^PASS row-uri ' "$root/row-uri.log") == 1 ]]
    grep -Fx "$marker" "$root/row-uri.log"
done
