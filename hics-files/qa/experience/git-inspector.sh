#!/usr/bin/env bash
# E05. Nested repository and optional helper.
set -euo pipefail
umask 077
app=$(realpath "$1")
base=$(realpath -m "$2")
mkdir "$base"
mkdir "$base"/{home,run,cache,config,data,state,storage}
chmod 1777 "$base/storage"
export TMPDIR="$base/run"
python3 -B scripts/view_profile.py "$base/config"
plugin=$(realpath "$3")
python3 -B qa/experience/git-inspector.py "$plugin" "$base/home"
g++ -std=c++20 -shared -fPIC -o "$base/probe.so" qa/experience/git-inspector.cpp $(pkg-config --cflags --libs Qt6Quick Qt6Test)
printf '%s\n' '#!/usr/bin/bash' 'printf x >>/work/invoked' 'exec /plugin "$@"' >"$base/wrap"
chmod 700 "$base/wrap"
for mode in present absent; do
    mount=()
    extra=()
    if [[ $mode == present ]]; then
        mount=(--ro-bind "$base/wrap" /hics-fm-git)
    else
        mv "$base/invoked" "$base/present-count"
        extra=(NO_PLUGIN=1)
    fi
    timeout 50 bwrap --die-with-parent --unshare-all --new-session --ro-bind /usr /usr \
        --symlink usr/lib /lib --symlink usr/lib /lib64 --ro-bind /etc /etc --proc /proc --dev /dev \
        --ro-bind "$app" /app --ro-bind "$plugin" /plugin "${mount[@]}" --bind "$base" /work --bind "$base/storage" /tmp --chdir /work/home/nested \
        /usr/bin/env -i "${extra[@]}" HOME=/work/home/nested XDG_STATE_HOME=/work/state XDG_CACHE_HOME=/work/cache XDG_CONFIG_HOME=/work/config \
        XDG_DATA_HOME=/work/data XDG_RUNTIME_DIR=/work/run TMPDIR=/work/run QT_FORCE_STDERR_LOGGING=1 \
        HICS_FM_UI_LANGUAGE=ru PATH=/usr/bin LANG=ru_RU.UTF-8 QT_QPA_PLATFORM=offscreen QT_QUICK_BACKEND=software LD_PRELOAD=/work/probe.so \
        /app >"$base/$mode.log" 2>&1 || { tail -12 "$base/$mode.log"; exit 1; }
    grep 'PASS E05' "$base/$mode.log"
    if grep 'hics-fm-qml:' "$base/$mode.log"; then exit 1; fi
done
