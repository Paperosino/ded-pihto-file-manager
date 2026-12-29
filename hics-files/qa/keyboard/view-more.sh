#!/usr/bin/env bash
# REQ-KBD-131 §8.2.1. The coordinator owns qa.lock.
set -euo pipefail
umask 077
app=$(realpath -e "$1")
base=$(realpath -m "$2")
cases=(secondary glob branch)
if (( $# == 3 )); then
    case "$3" in
        secondary|glob|branch) cases=("$3") ;;
        *) echo "unknown case" >&2; exit 2 ;;
    esac
elif (( $# != 2 )); then
    exit 2
fi
case "$(findmnt -n -T "$(dirname "$base")" -o FSTYPE)" in
    ""|tmpfs|ramfs) echo "need disk-backed output parent" >&2; exit 1 ;;
esac
mkdir "$base"
export TMPDIR="$base"
g++ -std=c++17 -shared -fPIC -o "$base/probe.so" qa/keyboard/view-more.cpp \
    $(pkg-config --cflags --libs Qt6Quick Qt6Test)
sha256sum "$app" "$base/probe.so" > "$base/inputs.sha256"
for mode in "${cases[@]}"; do
    root="$base/$mode"
    mkdir "$root" "$root"/{home,run,cache,config,data,state,storage}
    python3 -B scripts/view_profile.py "$root/config"
    case "$mode" in
        secondary)
            printf 'aaaa' > "$root/home/a"
            printf 'bbbb' > "$root/home/b"
            printf 'c' > "$root/home/c"
            printf 'zzzzzzzz' > "$root/home/z"
            frame=secondary ;;
        glob)
            touch "$root/home"/{a1,A2,b3}
            frame=glob-error ;;
        branch)
            mkdir -p "$root/home/one/two"
            printf 'root' > "$root/home/twin.txt"
            printf 'nested' > "$root/home/one/two/twin.txt"
            frame=branch ;;
    esac
    timeout 90 bwrap --die-with-parent --unshare-all --new-session --ro-bind /usr /usr \
        --ro-bind-try /var/cache/fontconfig /var/cache/fontconfig --symlink usr/lib /lib \
        --symlink usr/lib /lib64 --ro-bind /etc /etc --proc /proc --dev /dev \
        --ro-bind "$app" /app --ro-bind "$base/probe.so" /probe.so --bind "$root" /work \
        --bind "$root/storage" /var/tmp --bind "$root/storage" /tmp --chdir /work/home \
        /usr/bin/env -i HOME=/work/home VIEW_CASE="$mode" XDG_STATE_HOME=/work/state \
        XDG_CACHE_HOME=/work/cache XDG_CONFIG_HOME=/work/config XDG_DATA_HOME=/work/data \
        XDG_RUNTIME_DIR=/work/run TMPDIR=/work/run PATH=/usr/bin LANG=en_US.UTF-8 \
        QT_QPA_PLATFORM=offscreen QT_QUICK_BACKEND=software LD_PRELOAD=/probe.so /app 9>&- \
        > "$root/probe.log" 2>&1 || {
            status=$?
            echo "$mode exited $status" >&2
            tail -30 "$root/probe.log" >&2
            exit "$status"
        }
    if grep -E 'hics-fm-qml:|Ambiguous shortcut|Object or context destroyed during incubation' "$root/probe.log" >&2; then
        exit 1
    fi
    test -s "$root/$frame.png"
    grep -Fx "PASS view-more $mode" "$root/probe.log"
done
sha256sum --quiet -c "$base/inputs.sha256"
