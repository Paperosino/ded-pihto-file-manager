#!/usr/bin/env bash
set -euo pipefail
source_dir=$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")" && pwd)
build_dir=${1:?Usage: run-probe.sh /absolute/disk/build-dir [--native-only]}
shift
case "$build_dir" in /*) ;; *) echo 'Build directory must be absolute' >&2; exit 2;; esac
build_dir=$(realpath -m -- "$build_dir")
case "$build_dir" in /tmp|/tmp/*|/dev/shm|/dev/shm/*)
    echo 'Build directory must use the task disk workspace' >&2; exit 2;; esac
existing_parent=$build_dir
while [[ ! -e $existing_parent ]]; do existing_parent=$(dirname -- "$existing_parent"); done
case $(findmnt -n -o FSTYPE -T "$existing_parent") in tmpfs|ramfs)
    echo 'Build directory must reside on disk, not tmpfs/ramfs' >&2; exit 2;; esac
mkdir -p -- "$build_dir"
probe_target=filename-paste-probe
if [[ ${1-} == --native-only ]]; then
    probe_target=filename-paste-native
    shift
fi
cmake -S "$source_dir" -B "$build_dir"
cmake --build "$build_dir" --target "$probe_target" --parallel 2
QT_QPA_PLATFORM=${QT_QPA_PLATFORM:-offscreen} "$build_dir/$probe_target" "$@"
