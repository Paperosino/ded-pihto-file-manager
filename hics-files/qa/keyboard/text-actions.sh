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
printf '%s' untouched > "$root/home/origin.txt"
identity=$(stat -c '%d:%i:%h:%s:%y:%z' "$root/home/origin.txt")
g++ -std=c++17 -shared -fPIC -o "$root/probe.so" qa/keyboard/text-actions.cpp \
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
for field in newFolderName commandQuery; do
    marker="PASS text-actions $field select copy cut paste delete undo redo escape"
    [[ $(grep -Fxc "$marker" "$root/probe.log") == 1 ]]
done
shopt -s dotglob nullglob
files=("$root/home"/*)
[[ ${#files[@]} == 1 && ${files[0]} == "$root/home/origin.txt" && ! -L ${files[0]} ]]
[[ $(stat -c '%d:%i:%h:%s:%y:%z' "${files[0]}") == "$identity" ]]
printf '%s' untouched | cmp - "${files[0]}"
echo 'PASS keyboard text-actions rename palette unchanged file'
