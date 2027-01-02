#!/usr/bin/env bash
# Synthetic home, isolated settings and no host session bus.
set -euo pipefail
umask 077
ulimit -c 0
app=$(realpath -e "$1")
out=$(realpath -m "$2")
mkdir "$out"
export TMPDIR="$out"
g++ -std=c++20 -shared -fPIC -Wall -Wextra -Werror qa/experience/session-theme.cpp \
    -o "$out/probe.so" $(pkg-config --cflags --libs Qt6Quick Qt6Test)
sha256sum "$app" "$out/probe.so" >"$out/inputs.sha256"
failed=0
# The third argument is a complete, readable HICS scheme, copied for both sessions.
read -r surface primary < <(python3 -B - "$3" <<'PYTHON'
import json, sys
with open(sys.argv[1]) as f:
    colours = json.load(f)["colours"]
print("#"+colours["surface"], "#"+colours["primary"])
PYTHON
)
for desktop in HICS:Hyprland KDE; do
    d="$out/$desktop"
    mkdir -p "$d"/{home,run,config,data,cache,state/hics,storage}
    chmod 1777 "$d/storage"
    cp "$3" "$d/state/hics/scheme.json"
    python3 -B scripts/view_profile.py "$d/config" --name-order
    if ! timeout 60 bwrap --die-with-parent --unshare-all --new-session --cap-drop ALL \
        --ro-bind /usr /usr --ro-bind-try /var/cache/fontconfig /var/cache/fontconfig \
        --symlink usr/lib /lib --symlink usr/lib /lib64 --ro-bind /etc /etc --proc /proc --dev /dev \
        --ro-bind "$app" /app --ro-bind "$out/probe.so" /probe.so --bind "$d" /work \
        --bind "$d/storage" /var/tmp --bind "$d/storage" /tmp --chdir /work/home \
        /usr/bin/env -i HOME=/work/home XDG_STATE_HOME=/work/state XDG_CACHE_HOME=/work/cache \
        XDG_CONFIG_HOME=/work/config XDG_DATA_HOME=/work/data XDG_RUNTIME_DIR=/work/run TMPDIR=/work/run \
        XDG_CURRENT_DESKTOP="$desktop" EXPECTED_SURFACE="$surface" EXPECTED_PRIMARY="$primary" \
        QT_FORCE_STDERR_LOGGING=1 PATH=/usr/bin LANG=en_US.UTF-8 \
        QT_QPA_PLATFORM=offscreen QT_QUICK_BACKEND=software LD_PRELOAD=/probe.so /app >"$d/probe.log" 2>&1 ||
        grep -E 'hics-fm-qml:|Ambiguous shortcut|ReferenceError:|TypeError:|Binding loop|^FAIL ' "$d/probe.log" ||
        ! grep -F "PASS $desktop " "$d/probe.log"; then
        tail -6 "$d/probe.log"
        failed=1
    fi
done
sha256sum --check --status "$out/inputs.sha256"
exit "$failed"
