#!/usr/bin/env bash
# Explicit Linux acceptance on an X11/Xwayland display. No silent RHI fallback.
set -eu
binary=${1:?path to MotionBackendTests}
export QT_FORCE_STDERR_LOGGING=1
unset QT_QUICK_BACKEND QSG_RHI_BACKEND
QT_QPA_PLATFORM=offscreen QT_QUICK_BACKEND=software timeout 15 "$binary" software
for api in opengl vulkan; do
    QT_QPA_PLATFORM=xcb QSG_RHI_BACKEND="$api" timeout 15 "$binary" "$api"
done
