#!/usr/bin/env bash
# REQ-KBD-131 §8.2.6. A private mount substitutes sleep only for the delay action.
set -euo pipefail
umask 077
app=$(realpath "$1")
base=$(realpath -m "$2")
mkdir "$base"
mkdir "$base"/{home,run,cache,config,data,state,storage,trace}
chmod 1777 "$base/storage"
export TMPDIR="$base/run"
python3 -B scripts/view_profile.py "$base/config"
python3 -B qa/keyboard/actions-extended.py prepare "$base"
gcc -Wall -Wextra -Werror -shared -fPIC -o "$base/entry.so" qa/keyboard/actions-extended-entry.c
printf '/entry.so\n' >"$base/preload"
g++ -shared -fPIC -o "$base/probe.so" qa/keyboard/actions-extended.cpp $(pkg-config --cflags --libs Qt6Quick Qt6Test)
timeout 60 bwrap --die-with-parent --unshare-all --new-session --ro-bind /usr /usr \
    --ro-bind /usr/bin/sleep /usr/bin/dirname --ro-bind-try /var/cache/fontconfig /var/cache/fontconfig \
    --symlink usr/lib /lib --symlink usr/lib /lib64 --ro-bind /etc/fonts /etc/fonts --ro-bind-try /etc/ld.so.cache /etc/ld.so.cache \
    --ro-bind "$base/entry.so" /entry.so --ro-bind "$base/preload" /etc/ld.so.preload \
    --proc /proc --dev /dev \
    --ro-bind "$app" /app --ro-bind "$base/probe.so" /probe.so --bind "$base" /work \
    --bind "$base/storage" /var/tmp --bind "$base/storage" /tmp --chdir /work/home \
    /usr/bin/env -i HOME=/work/home XDG_STATE_HOME=/work/state XDG_CACHE_HOME=/work/cache \
    XDG_CONFIG_HOME=/work/config XDG_DATA_HOME=/work/data XDG_RUNTIME_DIR=/work/run TMPDIR=/work/run \
    PATH=/usr/bin LANG=en_US.UTF-8 QT_QPA_PLATFORM=offscreen QT_QUICK_BACKEND=software \
    /usr/bin/strace -ff -ttt -q -s 512 -e trace=execve,execveat,kill,wait4,waitid \
    -o /work/trace/calls -E LD_PRELOAD=/probe.so /app 9>&- >"$base/actions.log" 2>&1 || {
    tail -30 "$base/actions.log" >&2
    exit 1
}
python3 -B qa/keyboard/actions-extended.py verify "$base"
