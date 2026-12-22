#!/usr/bin/env bash
set -euo pipefail
out=$(realpath -m "$1")
mkdir -p "$out"
qt=crates/hics-fm-qt/cpp
"$(pkg-config --variable=libexecdir Qt6Core)/moc" "$qt/desktop_progress.h" -o "$out/moc.cpp"
g++ -std=c++20 -Wall -Wextra -Werror -fPIC -I"$qt" qa/folder-state/sleep-monitor.cpp \
    "$qt/desktop_progress.cpp" "$out/moc.cpp" -o "$out/monitor" $(pkg-config --cflags --libs Qt6Gui Qt6DBus)
dbus-run-session -- bash -c 'export DBUS_SYSTEM_BUS_ADDRESS="$DBUS_SESSION_BUS_ADDRESS"; exec "$1"' _ "$out/monitor"
