#!/usr/bin/env bash
# REQ-KBD-001. The coordinator holds qa.lock.
set -euo pipefail
umask 077
[[ $# == 2 ]] || exit 2
app=$(realpath -e "$1")
root=$(realpath -m "$2")
case "$(findmnt -n -T "$(dirname "$root")" -o FSTYPE)" in
    ""|tmpfs|ramfs) echo "need disk-backed output parent" >&2; exit 1 ;;
esac
mkdir "$root" "$root"/{home,run,cache,config,data,state,storage}
chmod 1777 "$root/storage"
export TMPDIR="$root/run"
python3 -B scripts/view_profile.py "$root/config"
printf '\n[search.index]\nenabled = false\n' >> "$root/config/hics-fm/config.toml"
mkdir "$root/home/parts"
touch "$root/home"/{Ab,ab,cab} "$root/home/parts"/{00000..01000}-keep.txt
g++ -std=c++17 -shared -fPIC -o "$root/probe.so" qa/keyboard/search-pages.cpp \
    $(pkg-config --cflags --libs Qt6Quick Qt6Test)
sha256sum "$app" "$root/probe.so" > "$root/inputs.sha256"
timeout -k 5 90 bwrap --die-with-parent --unshare-all --new-session --cap-drop ALL \
    --ro-bind /usr /usr --ro-bind-try /var/cache/fontconfig /var/cache/fontconfig \
    --symlink usr/lib /lib --symlink usr/lib /lib64 --ro-bind /etc /etc --proc /proc --dev /dev \
    --ro-bind "$app" /app --ro-bind "$root/probe.so" /probe.so --bind "$root" /work \
    --bind "$root/storage" /var/tmp --bind "$root/storage" /tmp --chdir /work/home \
    /usr/bin/env -i HOME=/work/home XDG_STATE_HOME=/work/state XDG_CACHE_HOME=/work/cache \
    XDG_CONFIG_HOME=/work/config XDG_DATA_HOME=/work/data XDG_RUNTIME_DIR=/work/run TMPDIR=/work/run \
    PATH=/usr/bin LANG=en_US.UTF-8 HICS_FM_UI_LANGUAGE=en QT_QPA_PLATFORM=offscreen \
    QT_QUICK_BACKEND=software LD_PRELOAD=/probe.so /app 9>&- \
    > "$root/probe.log" 2>&1 || { tail -30 "$root/probe.log" >&2; exit 1; }
if grep -E 'hics-fm-qml:|Ambiguous shortcut|ReferenceError:|TypeError:' "$root/probe.log" >&2; then
    exit 1
fi
sha256sum --check --status "$root/inputs.sha256"
for method in keyboard pointer; do
    marker="PASS search-pages $method case glob reset 1000+1 return focus"
    [[ $(grep -Fxc "$marker" "$root/probe.log") == 1 ]]
done
echo 'PASS keyboard pointer filter case glob search pages 1000+1 focus'
