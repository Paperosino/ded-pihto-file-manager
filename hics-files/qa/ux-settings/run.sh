#!/usr/bin/env bash
# REQ-UX-003: Run under the coordinator QA lock with an unused disk output path.
set -euo pipefail
umask 077
app=$(realpath -e "$1")
out=$(realpath -m "$2")
case "$(findmnt -no FSTYPE -T "$(dirname "$out")")" in tmpfs|ramfs|"") exit 1 ;; esac
cd "$(dirname "$0")/../.."
mkdir "$out"
export TMPDIR="$out"
g++ -std=c++20 -shared -fPIC -Wall -Wextra -Werror qa/ux-settings/probe.cpp \
    -o "$out/probe.so" $(pkg-config --cflags --libs Qt6Quick Qt6Test) -ldl
for mode in setting save remove compare; do
    d="$out/$mode"
    mkdir -p "$d"/{home,dest,run,config,data,cache,state,storage}
    chmod 1777 "$d/storage"
    python3 -B scripts/view_profile.py "$d/config"

    cat >> "$d/config/hics-fm/config.toml" <<'CONFIG'
# ux-fixture
[ops]
rename_presets = [{name="First", spec={mode="Pattern", pattern="other-{nn}", scope="Name"}}]
CONFIG
    printf abc > "$d/home/a.txt"
    printf 12345 > "$d/dest/a.txt"
    if [[ $mode == save || $mode == remove ]]; then printf def > "$d/home/b.txt"; fi
    python3 -B qa/ux-settings/check.py "$d" "$mode" \
    timeout -k 3 45 bwrap --die-with-parent --unshare-all --new-session --cap-drop ALL \
        --ro-bind /usr /usr --ro-bind-try /var/cache/fontconfig /var/cache/fontconfig \
        --symlink usr/lib /lib --symlink usr/lib /lib64 --ro-bind /etc /etc --proc /proc --dev /dev \
        --ro-bind "$app" /app --ro-bind "$out/probe.so" /probe.so --bind "$d" /work \
        --bind "$d/storage" /var/tmp --bind "$d/storage" /tmp --chdir /work/home \
        /usr/bin/env -i HOME=/work/home MODE="$mode" XDG_STATE_HOME=/work/state XDG_CACHE_HOME=/work/cache \
        XDG_CONFIG_HOME=/work/config XDG_DATA_HOME=/work/data XDG_RUNTIME_DIR=/work/run TMPDIR=/work/run \
        QT_SCALE_FACTOR=1 QT_FORCE_STDERR_LOGGING=1 PATH=/usr/bin LANG=en_US.UTF-8 QT_QPA_PLATFORM=offscreen \
        QT_QUICK_BACKEND=software LD_PRELOAD=/probe.so /app
    if grep -E 'hics-fm-qml:|Ambiguous shortcut' "$d/probe.log" >&2; then exit 1; fi
done
