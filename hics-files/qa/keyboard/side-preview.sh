#!/usr/bin/env bash
# §13 rows 70/103 and optional Ctrl+4 contexts. No desktop session, application calls or copied QML.
set -euo pipefail
umask 077
if [[ -z ${1:-} || -z ${2:-} ]] || { (( $# != 2 )) && [[ $# != 3 || ${3:-} != context ]]; }; then
    echo 'usage: side-preview.sh APP OUTPUT [context]' >&2
    exit 2
fi
app=$(realpath -e -- "$1")
helper="$(dirname -- "$app")/hics-fm-preview"
[[ -f $app && -x $app && -f $helper && -x $helper ]] ||
    { echo 'Missing application or executable sibling hics-fm-preview' >&2; exit 2; }
mkdir -- "$2"
out=$(realpath -e -- "$2")
cd -- "$(dirname -- "$0")/../.."
mkdir "$out"/{build,original}
export TMPDIR="$out/build"
printf %s 'MMMMMMMM' >"$out/original/a.txt"
printf %s 'iii' >"$out/original/b.txt"
g++ -std=c++20 -Wall -Wextra -Werror -shared -fPIC -o "$out/probe.so" qa/keyboard/side-preview.cpp \
    $(pkg-config --cflags --libs Qt6Quick Qt6Test)

phases=(reference keyboard)
if [[ ${3:-} == context ]]; then
    phases=(region tree address rename)
fi
for size in 1100x760 640x480; do
    mkdir "$out/$size"
    for phase in "${phases[@]}"; do
        work="$out/$size/$phase"
        mkdir -p "$work"/{home,run,config,state,cache,data,storage}
        chmod 1777 "$work/storage"
        cp "$out"/original/*.txt "$work/home/"
        python3 -B scripts/view_profile.py "$work/config"
        binds=()
        case $phase in
            reference) frames=(clean-b clean-b-panel closed-b) ;;
            keyboard)
                binds=(--ro-bind "$out/$size/reference/clean-b-panel.png" /reference/clean-b-panel.png)
                frames=(first-a first-a-panel down-b down-b-panel home-a home-a-panel closed-a
                        vim-a vim-a-panel vim-closed) ;;
            region) frames=(open open-panel outside focused returned moved moved-panel) ;;
            tree) frames=(open open-panel tree restored restored-panel) ;;
            address|rename) frames=(open open-panel editing cancelled) ;;
        esac
        log="$work/probe.log"
        timeout -k 3 90 bwrap --die-with-parent --unshare-all --new-session --cap-drop ALL \
            --ro-bind /usr /usr --ro-bind-try /var/cache/fontconfig /var/cache/fontconfig \
            --symlink usr/lib /lib --symlink usr/lib /lib64 --ro-bind /etc /etc --proc /proc --dev /dev \
            --ro-bind "$app" /app --ro-bind "$helper" /hics-fm-preview \
            --ro-bind "$out/probe.so" /probe.so --bind "$work" /work "${binds[@]}" \
            --bind "$work/storage" /var/tmp --bind "$work/storage" /tmp --chdir /work/home \
            /usr/bin/env -i HOME=/work/home XDG_STATE_HOME=/work/state XDG_CACHE_HOME=/work/cache \
            XDG_CONFIG_HOME=/work/config XDG_DATA_HOME=/work/data XDG_RUNTIME_DIR=/work/run \
            TMPDIR=/work/run PATH=/usr/bin LANG=en_US.UTF-8 QT_QPA_PLATFORM=offscreen \
            QT_QUICK_BACKEND=software QT_SCALE_FACTOR=1 PHASE="$phase" WIDTH="${size%x*}" HEIGHT="${size#*x}" \
            LD_PRELOAD=/probe.so /app >"$log" 2>&1 || { tail -30 "$log" >&2; exit 1; }
        if grep -E 'hics-fm-qml:|Ambiguous shortcut|^FAIL ' "$log" >&2 ||
           [[ $(grep -Fxc "side-preview verified $size $phase" "$log") != 1 ]]; then
            tail -30 "$log" >&2
            exit 1
        fi
        for frame in "${frames[@]}"; do test -s "$work/$frame.png"; done
        diff -r --no-dereference "$out/original" "$work/home"
    done
    if [[ ${3:-} == context ]]; then
        echo "PASS side-preview $size Ctrl+4 region Escape tree address rename"
    else
        echo "PASS side-preview $size Ctrl+Alt+O Home Down Home focus pixels Vim zi"
    fi
done
