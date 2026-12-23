#!/usr/bin/env bash
# Native installation. DESTDIR stages packages. Never escalate privileges.
set -euo pipefail
root=$(cd "$(dirname "$0")" && pwd)
prefix=${PREFIX:-"$HOME/.local"}
build=${BUILD_DIR:-"$root/build/native"}
[[ "$prefix" == /* && "$build" == /* && ( -z ${DESTDIR:-} || "$DESTDIR" == /* ) ]] || {
    echo 'PREFIX, BUILD_DIR and DESTDIR must be absolute' >&2
    exit 2
}
case "${1:-}" in
    --install-only) ;;
    "")
        cmake -S "$root" -B "$build" -G Ninja -DCMAKE_BUILD_TYPE=Release -DCMAKE_INSTALL_PREFIX="$prefix"
        cmake --build "$build" --parallel "${CARGO_BUILD_JOBS:-3}"
        ;;
    *) echo 'usage: install.sh [--install-only]' >&2; exit 2 ;;
esac
cmake --install "$build" --prefix "$prefix"
