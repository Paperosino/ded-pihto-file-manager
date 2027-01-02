#!/usr/bin/env bash
# REQ-UX-003. The integration coordinator owns qa.lock.
set -euo pipefail
umask 077
app=$(realpath -e -- "$1")
[[ -x $app && -f $app ]]
case "$(findmnt -n -T "$(dirname -- "$2")" -o FSTYPE)" in
    ""|tmpfs|ramfs) echo "need disk output parent" >&2; exit 2 ;;
esac
mkdir -- "$2"
out=$(realpath -e -- "$2")
mkdir "$out/build"
export TMPDIR="$out/build"
cd "$(dirname "$0")/../.."
g++ -std=c++20 -shared -fPIC qa/places-progress/probe.cpp -o "$out/build/probe.so" \
    $(pkg-config --cflags --libs Qt6Quick Qt6Test) -ldl
sha256sum "$app" "$out/build/probe.so" > "$out/inputs.sha256"
for op in import pin editor section; do
    for route in button escape; do
        base="$out/$op-$route"
        mkdir "$base"
        mkdir "$base"/{home,run,cache,config,data,state,storage}
        chmod 1777 "$base/storage"
        python3 -B scripts/view_profile.py "$base/config"
        python3 -B qa/places-progress/check.py prepare "$base" "$op" "$route"
        timeout -k 3 35 bwrap --die-with-parent --unshare-all --new-session \
            --ro-bind /usr /usr --ro-bind-try /var/cache/fontconfig /var/cache/fontconfig \
            --symlink usr/lib /lib --symlink usr/lib /lib64 --ro-bind /etc /etc --proc /proc --dev /dev \
            --ro-bind "$app" /app --ro-bind "$out/build/probe.so" /probe.so --bind "$base" /work \
            --bind "$base/storage" /var/tmp --bind "$base/storage" /tmp --chdir /work/home \
            /usr/bin/env -i HOME=/work/home XDG_STATE_HOME=/work/state OP="$op" ROUTE="$route" \
            XDG_CACHE_HOME=/work/cache XDG_CONFIG_HOME=/work/config XDG_DATA_HOME=/work/data \
            XDG_RUNTIME_DIR=/work/run TMPDIR=/work/run PATH=/usr/bin LANG=en_US.UTF-8 \
            QT_QPA_PLATFORM=offscreen QT_QUICK_BACKEND=software LD_PRELOAD=/probe.so /app 9>&- \
            >"$base/probe.log" 2>&1 || { tail -30 "$base/probe.log" >&2; exit 1; }
        python3 -B qa/places-progress/check.py verify "$base" "$op" "$route"
    done
done
sha256sum --check "$out/inputs.sha256"
echo 'PASS UX003 places-progress 8/8'
