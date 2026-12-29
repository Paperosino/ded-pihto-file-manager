#!/usr/bin/env bash
# REQ-KBD-131, Columns sidebar (REQ-THM-154).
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
mkdir "$base"/{home,run,cache,config,data,state,storage}
chmod 1777 "$base/storage"
export TMPDIR="$base/run"
python3 -B scripts/view_profile.py "$base/config"
printf '%s' 'First panel: cedar' > "$base/home/a.txt"
printf '%s' 'Second panel: maple' > "$base/home/b.txt"
touch -t 202501011200 "$base/home/"*.txt
g++ -std=c++17 -shared -fPIC -o "$base/probe.so" qa/keyboard/sidebar-preview.cpp $(pkg-config --cflags --libs Qt6Quick Qt6Test)
sha256sum "$app" "$preview" "$base/probe.so" > "$base/inputs.sha256"
timeout 90 bwrap --die-with-parent --unshare-all --new-session --ro-bind /usr /usr --ro-bind-try /var/cache/fontconfig /var/cache/fontconfig \
    --symlink usr/lib /lib --symlink usr/lib /lib64 --ro-bind /etc /etc --proc /proc --dev /dev \
    --ro-bind "$app" /app --ro-bind "$preview" /hics-fm-preview --ro-bind "$base/probe.so" /probe.so --bind "$base" /work \
    --bind "$base/storage" /var/tmp --bind "$base/storage" /tmp --chdir /work/home \
    /usr/bin/env -i HOME=/work/home XDG_STATE_HOME=/work/state \
    XDG_CACHE_HOME=/work/cache XDG_CONFIG_HOME=/work/config XDG_DATA_HOME=/work/data XDG_RUNTIME_DIR=/work/run TMPDIR=/work/run \
    PATH=/usr/bin LANG=en_US.UTF-8 TZ=UTC HICS_FM_UI_LANGUAGE=en QT_QPA_PLATFORM=offscreen QT_QUICK_BACKEND=software LD_PRELOAD=/probe.so /app 9>&- \
    >"$base/sidebar-preview.log" 2>&1 || { echo "sidebar-preview exited $?" >&2; tail -30 "$base/sidebar-preview.log" >&2; exit 1; }
if grep -E 'hics-fm-qml:|Ambiguous shortcut' "$base/sidebar-preview.log" >&2; then
    exit 1
fi
grep "^PASS sidebar-preview " "$base/sidebar-preview.log"
