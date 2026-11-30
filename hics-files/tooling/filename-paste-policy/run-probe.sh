#!/usr/bin/env bash
set -euo pipefail
source_dir=$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")" && pwd)
build_dir=${1:?Usage: run-probe.sh /absolute/disk/build-dir [--native-only]}
shift
case "$build_dir" in /*) ;; *) echo 'Build directory must be absolute' >&2; exit 2;; esac
mkdir -p -- "$build_dir"
if [[ $(findmnt -n -o FSTYPE -T "$build_dir") == tmpfs ]]; then
    echo 'Build directory must reside on disk, not tmpfs' >&2; exit 2
fi
cmake -S "$source_dir" -B "$build_dir"
cmake --build "$build_dir" --parallel 2
QT_QPA_PLATFORM=${QT_QPA_PLATFORM:-offscreen} "$build_dir/filename-paste-probe" "$@"
