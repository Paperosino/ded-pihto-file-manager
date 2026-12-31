#!/usr/bin/env bash
# Run after properties-tabs.sh. Third argument is the extracted gvfs-dnssd backend.
set -euo pipefail
app=$(realpath -e "$1")
base=$(realpath -e "$2")
backend=$(realpath -e "$3")
mkdir "$base"/{remote,mounts}
mkdir -m 700 "$base/remote/runtime"
printf '[Mount]\nType=dav;davs\nExec=/dav\nAutoMount=false\n' >"$base/mounts/dav.mount"
cp -a "$base"/{home,run,config,cache,data,state,storage,probe.so} "$base/remote/"
cat >"$base/inner" <<'INNER'
set -eu
exec bwrap --die-with-parent --unshare-user --uid 1000 --gid 1000 --cap-drop ALL \
    --ro-bind /usr /usr --symlink usr/lib /lib --symlink usr/lib /lib64 --ro-bind /etc /etc \
    --proc /proc --dev /dev --ro-bind /app /app --ro-bind /hics-fm-preview /hics-fm-preview \
    --bind /work /work --ro-bind "$1" /work/run/gvfs/dav:host=fixture \
    --bind /work/storage /var/tmp --bind /work/storage /tmp --chdir /work/home \
    /usr/bin/env -i HOME=/work/home XDG_STATE_HOME=/work/state XDG_CACHE_HOME=/work/cache \
    XDG_CONFIG_HOME=/work/config XDG_DATA_HOME=/work/data XDG_RUNTIME_DIR=/work/run TMPDIR=/work/run \
    LANG=ru_RU.UTF-8 PATH=/usr/bin QT_QPA_PLATFORM=offscreen QT_QUICK_BACKEND=software LD_PRELOAD=/work/probe.so /app
INNER
# Only the disposable mount namespace needs FUSE. The app enters a separate
# unprivileged user namespace and receives the DAV mount read-only.
timeout 70 bwrap --die-with-parent --unshare-all --uid 0 --gid 0 --new-session \
    --cap-add CAP_SYS_ADMIN --cap-add CAP_SETFCAP --cap-add CAP_SETUID --cap-add CAP_SETGID \
    --ro-bind /usr /usr --ro-bind "$backend" /dav --ro-bind "$base/mounts" /usr/share/gvfs/mounts \
    --symlink usr/lib /lib --symlink usr/lib /lib64 --symlink usr/bin /bin --ro-bind /etc /etc \
    --proc /proc --dev /dev --dev-bind /dev/fuse /dev/fuse --bind "$base/remote/runtime" /runtime \
    --ro-bind "$app" /app --ro-bind "$(dirname "$app")/hics-fm-preview" /hics-fm-preview \
    --bind "$base/remote" /work --ro-bind "$base/inner" /inner \
    --ro-bind "$PWD/qa/experience/properties-dav.py" /fixture.py --tmpfs /tmp --chdir /tmp \
    /usr/bin/env -i HOME=/tmp XDG_RUNTIME_DIR=/runtime PATH=/usr/bin LANG=C.UTF-8 \
    dbus-run-session -- python3 -B /fixture.py >"$base/remote.log" 2>&1 || { tail -16 "$base/remote.log"; exit 1; }
grep '^GVfs ' "$base/remote.log"
grep 'PROPFIND .*207' "$base/remote.log"
grep '^PASS properties tabs' "$base/remote.log"
