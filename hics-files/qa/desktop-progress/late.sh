#!/usr/bin/env bash
set -euo pipefail
ulimit -c 0
work=$(mktemp -d)
trap 'rm -rf -- "$work"' EXIT
src=crates/hics-fm-qt/cpp
moc="$(pkg-config --variable=libexecdir Qt6Core)/moc"
"$moc" "$src/desktop_progress.h" -o "$work/meta.cpp"
"$moc" qa/desktop-progress/late.cpp -o "$work/late.moc"
read -ra flags <<< "$(pkg-config --libs --cflags Qt6Gui Qt6DBus)"
c++ -std=c++20 -Wall -Wextra -Werror -fPIC -I"$src" -I"$work" qa/desktop-progress/late.cpp \
    "$work/meta.cpp" "$src/desktop_progress.cpp" "${flags[@]}" -o "$work/late"
for id in 731 734; do
    QT_QPA_PLATFORM=offscreen dbus-run-session -- "$work/late" "$id"
    echo "PASS late progress reply id=$id"
done
