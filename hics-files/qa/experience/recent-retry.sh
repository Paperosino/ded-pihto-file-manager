#!/usr/bin/env bash
# H25. Only the isolated fixture controller may mount, never the Qt process.
set -euo pipefail
umask 077
locale=en_US.UTF-8
if [[ ${3:-en} == ru ]]; then locale=ru_RU.UTF-8; fi
app=$(realpath "$1")
base=$(realpath -m "$2")
mkdir "$base"
mkdir "$base"/{home,run,cache,config,data,state,storage,device,media,locked}
export TMPDIR="$base/run"
python3 -B scripts/view_profile.py "$base/config"
printf target >"$base/device/target.txt"
printf neighbor >"$base/home/neighbor.txt"
printf denied >"$base/locked/denied.txt"
chmod 000 "$base/locked/denied.txt"
cat >"$base/data/recently-used.xbel" <<'XBEL'
<xbel>
<bookmark href="file:///work/media/target.txt" modified="2026-11-03T00:00:00Z"/>
<bookmark href="file:///work/home/neighbor.txt" modified="2026-11-02T00:00:00Z"/>
<bookmark href="file:///work/locked/denied.txt" modified="2026-11-01T00:00:00Z"/>
</xbel>
XBEL
cp "$base/data/recently-used.xbel" "$base/original"
g++ -shared -fPIC -o "$base/probe.so" qa/experience/recent-retry.cpp $(pkg-config --cflags --libs Qt6Quick Qt6Test)
timeout -k 3 55 bwrap --die-with-parent --unshare-all --new-session --cap-add CAP_SYS_ADMIN --cap-add CAP_SETPCAP \
    --ro-bind /usr /usr --ro-bind-try /var/cache/fontconfig /var/cache/fontconfig \
    --symlink usr/lib /lib --symlink usr/lib /lib64 --ro-bind /etc /etc --proc /proc --dev /dev \
    --ro-bind "$app" /app --ro-bind "$base/probe.so" /probe.so --bind "$base" /work \
    --bind "$base/storage" /var/tmp --bind "$base/storage" /tmp --chdir /work/home \
    /usr/bin/env -i HOME=/work/home XDG_STATE_HOME=/work/state \
    XDG_CACHE_HOME=/work/cache XDG_CONFIG_HOME=/work/config XDG_DATA_HOME=/work/data XDG_RUNTIME_DIR=/work/run TMPDIR=/work/run \
    PATH=/usr/bin LANG="$locale" HICS_FM_UI_LANGUAGE="${3:-en}" QT_QPA_PLATFORM=offscreen QT_QUICK_BACKEND=software QT_FORCE_STDERR_LOGGING=1 /usr/bin/unshare --mount --propagation unchanged /usr/bin/bash -eu -c '
        python3 -c "import ctypes;lib=ctypes.CDLL(None,use_errno=True);lib.mount(b\"/work/device\",b\"/work/media\",None,4096,None)==0 or exit(ctypes.get_errno())"
        setpriv --bounding-set=-all --no-new-privs --inh-caps=-all --ambient-caps=-all env LD_PRELOAD=/probe.so /app &
        pid=$!
        for action in detach attach; do
            while [[ ! -e /work/$action ]]; do kill -0 "$pid"; sleep 0.02; done
            grep -q "^CapEff:.*0000000000000000" /proc/$pid/status
            if [[ $action == detach ]]; then
                python3 -c "import ctypes;lib=ctypes.CDLL(None,use_errno=True);lib.umount(b\"/work/media\")==0 or exit(ctypes.get_errno())"
                test ! -e /work/media/target.txt
            else
                python3 -c "import ctypes;lib=ctypes.CDLL(None,use_errno=True);lib.mount(b\"/work/device\",b\"/work/media\",None,4096,None)==0 or exit(ctypes.get_errno())"
                cmp /work/media/target.txt /work/device/target.txt
            fi
            cmp /work/original /work/data/recently-used.xbel
            touch /work/$action.done
        done
        wait "$pid"
    ' >"$base/app.log" 2>&1 || { tail -12 "$base/app.log"; exit 1; }
cmp "$base/original" "$base/data/recently-used.xbel"
grep -Fx 'PASS recent detach stable denied attach retry' "$base/app.log"
