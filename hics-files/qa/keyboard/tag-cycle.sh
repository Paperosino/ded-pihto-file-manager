#!/usr/bin/env bash
# REQ-KBD-131 / META-141. Each edit is checked after process exit.
set -euo pipefail
umask 077
app=$(realpath -e "$1")
base=$(realpath -m "$2")
case "$(findmnt -no FSTYPE -T "$(dirname "$base")")" in tmpfs|ramfs|"") exit 1 ;; esac
cd "$(dirname "$0")/../.."
mkdir "$base"
sha256sum -- "$app" >"$base/app.sha256"
export TMPDIR="$base"
prefix=
stages=(create conflict rename remove reopen)
if [[ ${3:-} == local ]]; then
    prefix=local-
    stages=(seed "${stages[@]}")
fi
fixture="$base/profile"
mkdir -p "$fixture"/{home,run,cache,config,data,state,storage}
chmod 1777 "$fixture/storage"
python3 -B scripts/view_profile.py "$fixture/config"
identities=$(python3 -B qa/keyboard/tag-cycle.py "${prefix}prepare" "$fixture")
g++ -std=c++20 -Wall -Wextra -Werror -shared -fPIC -o "$base/probe.so" qa/keyboard/tag-cycle.cpp \
    $(pkg-config --cflags --libs Qt6Quick Qt6Test)
for stage in "${stages[@]}"; do
    log="$base/$stage.log"
    timeout -k 3 45 bwrap --die-with-parent --unshare-all --new-session --cap-drop ALL \
        --ro-bind /usr /usr --ro-bind-try /var/cache/fontconfig /var/cache/fontconfig \
        --symlink usr/lib /lib --symlink usr/lib /lib64 --ro-bind /etc /etc --proc /proc --dev /dev \
        --ro-bind "$app" /app --ro-bind "$base/probe.so" /probe.so --bind "$fixture" /work \
        --bind "$fixture/storage" /var/tmp --bind "$fixture/storage" /tmp --chdir /work/home \
        /usr/bin/env -i HOME=/work/home STAGE="$stage" XDG_STATE_HOME=/work/state \
        XDG_CACHE_HOME=/work/cache XDG_CONFIG_HOME=/work/config XDG_DATA_HOME=/work/data \
        XDG_RUNTIME_DIR=/work/run TMPDIR=/work/run PATH=/usr/bin LANG=en_US.UTF-8 \
        QT_SCALE_FACTOR=1 QT_FORCE_STDERR_LOGGING=1 QT_QPA_PLATFORM=offscreen QT_QUICK_BACKEND=software LD_PRELOAD=/probe.so /app \
        >"$log" 2>&1 || { code=$?; tail -30 "$log" >&2; exit "$code"; }
    marker="PASS keyboard tag-cycle $stage"
    if grep -E 'hics-fm-qml:|Ambiguous shortcut|Binding loop' "$log" >&2 || [[ $(grep "^PASS keyboard tag-cycle " "$log") != "$marker" ]]; then
        tail -30 "$log" >&2
        exit 1
    fi
    python3 -B qa/keyboard/tag-cycle.py "$prefix$stage" "$fixture" "$identities"
    printf '%s and disk evidence\n' "${marker/tag-cycle /tag-cycle $prefix}"
done
sha256sum --check --status "$base/app.sha256"
