#!/usr/bin/env bash
# Synthetic home, isolated settings and no host session bus.
set -euo pipefail
umask 077
ulimit -c 0
app=$(realpath -e "$1")
out=$(realpath -m "$2")
mkdir "$out"
export TMPDIR="$out"
g++ -std=c++20 -shared -fPIC -Wall -Wextra -Werror qa/experience/ux-window.cpp \
    -o "$out/probe.so" $(pkg-config --cflags --libs Qt6Quick Qt6Test)
sha256sum "$app" "$out/probe.so" >"$out/inputs.sha256"
failed=0
for row in ru:100:1:0:0 ru:150:2:0:1 ru:200:2:1:0 ar:100:2:0:1 ar:150:1:1:0 ar:200:1:0:1; do
    IFS=: read -r lang scale theme contrast reduced <<<"$row"
    d="$out/$lang-$scale"
    mkdir -p "$d"/{home,run,config,data,cache,state,storage}
    chmod 1777 "$d/storage"
    python3 -B scripts/view_profile.py "$d/config" --name-order
    printf '\n[a11y]\nui_scale = %s\ntheme_mode = %s\nhigh_contrast = %s\n' \
        "$scale" "$theme" "$([[ $contrast == 1 ]] && echo true || echo false)" >>"$d/config/hics-fm/config.toml"
    touch "$d/home/Архив фотографий из командировки с длинным названием — версия 2026.txt" "$d/home/صورة قديمة.txt"
    if ! timeout 60 bwrap --die-with-parent --unshare-all --new-session --cap-drop ALL \
        --ro-bind /usr /usr --ro-bind-try /var/cache/fontconfig /var/cache/fontconfig \
        --symlink usr/lib /lib --symlink usr/lib /lib64 --ro-bind /etc /etc --proc /proc --dev /dev \
        --ro-bind "$app" /app --ro-bind "$out/probe.so" /probe.so --bind "$d" /work \
        --bind "$d/storage" /var/tmp --bind "$d/storage" /tmp --chdir /work/home \
        /usr/bin/env -i HOME=/work/home XDG_STATE_HOME=/work/state XDG_CACHE_HOME=/work/cache \
        XDG_CONFIG_HOME=/work/config XDG_DATA_HOME=/work/data XDG_RUNTIME_DIR=/work/run TMPDIR=/work/run \
        HICS_FM_UI_LANGUAGE="$lang" HICS_FM_REDUCED_MOTION="$reduced" UX_PROFILE="$row" \
        QT_FORCE_STDERR_LOGGING=1 PATH=/usr/bin LANG="${lang}_$([[ $lang == ru ]] && echo RU || echo SA).UTF-8" \
        QT_QPA_PLATFORM=offscreen QT_QUICK_BACKEND=software LD_PRELOAD=/probe.so /app >"$d/probe.log" 2>&1 ||
        grep -E 'hics-fm-qml:|Ambiguous shortcut|ReferenceError:|TypeError:|Binding loop|^FAIL ' "$d/probe.log" ||
        ! grep -Fx "PASS $row" "$d/probe.log"; then
        tail -6 "$d/probe.log"
        failed=1
    fi
done
sha256sum --check --status "$out/inputs.sha256"
exit "$failed"
