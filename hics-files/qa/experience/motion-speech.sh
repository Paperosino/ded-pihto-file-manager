#!/usr/bin/env bash
# HM-INP-005. MotionLab from the system Qt build, isolated Wayland and Orca.
set -euo pipefail
umask 077
ulimit -c 0
app=$(realpath "$1")
out=$(realpath -m "$2")
mkdir "$out" "$out"/{home,run,config,data,cache,state}
g++ -shared -fPIC -o "$out/probe.so" qa/experience/motion-speech.cpp $(pkg-config --cflags --libs Qt6Quick Qt6Test)
env -i HOME="$out/home" XDG_RUNTIME_DIR="$out/run" XDG_CONFIG_HOME="$out/config" XDG_CACHE_HOME="$out/cache" \
 XDG_STATE_HOME="$out/state" XDG_DATA_HOME="$out/data" TMPDIR="$out/run" LANG=en_US.UTF-8 PATH="$PATH" \
 GIO_USE_VFS=local GSETTINGS_BACKEND=memory HICS_ORCA_SPEECH_LOG="$out/speech.jsonl" NO_AT_BRIDGE=0 \
 LD_LIBRARY_PATH="${HICS_LABWC_LIB:-}" timeout -k 5 105 dbus-run-session -- bash -eu -c '
    WLR_BACKENDS=headless WLR_RENDERER=gles2 LIBGL_ALWAYS_SOFTWARE=1 WLR_HEADLESS_OUTPUTS=1 labwc -C "$XDG_CONFIG_HOME" >"$2/labwc.log" 2>&1 &
    compositor=$!
    export WAYLAND_DISPLAY=wayland-0
    for i in {1..100}; do
        [[ -S "$XDG_RUNTIME_DIR/$WAYLAND_DISPLAY" ]] && break
        kill -0 "$compositor" || exit 1
        sleep 0.1
    done
    /usr/lib/at-spi2-registryd >"$2/registry.log" 2>&1 &
    registry=$!
    PYTHONDONTWRITEBYTECODE=1 PYTHONPATH="$PWD/qa/a11y/fake_speechd" GDK_BACKEND=wayland GTK_A11Y=atspi XDG_SESSION_TYPE=wayland orca >"$2/orca.log" 2>&1 &
    reader=$!
    trap "kill $reader 2>/dev/null || true; wait $reader || true; kill $registry $compositor 2>/dev/null || true" EXIT
    for i in {1..200}; do
        if grep -qs speak "$HICS_ORCA_SPEECH_LOG"; then break; fi
        kill -0 "$reader" || exit 1
        sleep 0.1
    done
    grep -qs speak "$HICS_ORCA_SPEECH_LOG" || exit 1
    cd "$HOME"
    QT_FORCE_STDERR_LOGGING=1 QT_ACCESSIBILITY=1 QT_LINUX_ACCESSIBILITY_ALWAYS_ON=1 QT_QPA_PLATFORM=wayland QT_QUICK_BACKEND=software HICS_FM_UI_LANGUAGE=en LD_PRELOAD="$2/probe.so" "$1" --nested >"$2/app.log" 2>&1
' _ "$app" "$out"
grep -Fx "PASS nested accessible" "$out/app.log"
python3 -B qa/experience/motion-speech.py "$out/speech.jsonl"
