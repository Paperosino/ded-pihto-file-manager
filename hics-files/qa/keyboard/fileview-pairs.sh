#!/usr/bin/env bash
# REQ-KBD-001, compare independent input sessions against known fixtures.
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
g++ -std=c++17 -shared -fPIC -o "$base/probe.so" qa/keyboard/fileview-pairs.cpp $(pkg-config --cflags --libs Qt6Quick Qt6Test Qt6DBus)
sha256sum "$app" "$preview" "$base/probe.so" > "$base/inputs.sha256"
failed=0
for mode in pointer keys; do
    root="$base/$mode"
    mkdir "$root" "$root"/{home,run,cache,config,data,state,storage}
    chmod 1777 "$root/storage"
    python3 -B scripts/view_profile.py "$root/config"
    mkdir "$root/home/a"
    printf 'inside' > "$root/home/a/child.txt"
    printf 'other' > "$root/home/b.txt"
    printf 'paired preview' > "$root/home/z.txt"
    # REQ-META-009 sorts by mtime. Do not rely on equal timestamp tie breaking.
    touch -d @1700000000 "$root/home/b.txt"
    touch -d @1700000010 "$root/home/z.txt"
    timeout 90 bwrap --die-with-parent --unshare-all --new-session --ro-bind /usr /usr --ro-bind-try /var/cache/fontconfig /var/cache/fontconfig \
        --symlink usr/lib /lib --symlink usr/lib /lib64 --ro-bind /etc /etc --proc /proc --dev /dev \
        --ro-bind "$app" /app --ro-bind "$preview" /hics-fm-preview --ro-bind "$base/probe.so" /probe.so --bind "$root" /work \
        --bind "$root/storage" /var/tmp --bind "$root/storage" /tmp --chdir /work/home \
        /usr/bin/env -i HOME=/work/home PAIR_INPUT="$mode" XDG_STATE_HOME=/work/state \
        XDG_CACHE_HOME=/work/cache XDG_CONFIG_HOME=/work/config XDG_DATA_HOME=/work/data XDG_DATA_DIRS=/work/data XDG_RUNTIME_DIR=/work/run TMPDIR=/work/run \
        PATH=/usr/bin LANG=en_US.UTF-8 TZ=UTC HICS_FM_UI_LANGUAGE=en QT_QPA_PLATFORM=offscreen QT_QUICK_BACKEND=software dbus-run-session -- env LD_PRELOAD=/probe.so /app 9>&- \
        >"$root/fileview-pairs.log" 2>&1 || { echo "fileview-pairs exited $?" >&2; tail -30 "$root/fileview-pairs.log" >&2; failed=1; continue; }
    log="$root/fileview-pairs.log"
    if [[ $mode == keys ]]; then
        grep -Fx "PASS hovered b preview properties and portal descriptor z" "$log"
        grep -Fx "PASS child column properties and return" "$log"
    fi
    if grep -E 'hics-fm-qml:|Ambiguous shortcut' "$log" >&2 ||
       ! grep -Fx "PASS fileview-pairs $mode" "$log" ||
       ! grep '^RESULT ' "$log" > "$root/results" ||
       [[ $(wc -l < "$root/results") != 4 ]]; then
        echo "invalid result for $mode" >&2
        failed=1
    fi
done
(( failed == 0 )) || exit 1
diff -u "$base/pointer/results" "$base/keys/results"
cat "$base/keys/results"
