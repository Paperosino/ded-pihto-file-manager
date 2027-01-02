#!/usr/bin/env bash
# Executed as an unprivileged user in a disposable hosted PR container.
set -euo pipefail
: "${TMPDIR:?}" "${CARGO_TARGET_DIR:?}" "${GITHUB_SHA:?}"
[[ $(id -u) != 0 && $(git rev-parse HEAD) == "$GITHUB_SHA" ]]
case $(findmnt -no FSTYPE -T "$TMPDIR") in
    ''|tmpfs|ramfs) exit 2 ;;
esac
cargo fetch --locked --target x86_64-unknown-linux-gnu
build=(cargo build --offline --locked)
case "${1:?}" in
    ui)
        "${build[@]}" -p dpfm-app
        ;;
    million)
        "${build[@]}" -p dpfm-app
        ;;
    progress)
        "${build[@]}" -p dpfm-app
        ;;
    services)
        "${build[@]}" -p dpfm-backend-local -p dpfm-vfs -p dpfm-ops -p dpfm-search \
            --example chapter_ops --example cache_latency --example chapter_index \
            --example attribute_pressure --example idle_acceptance
        ;;
    files)
        "${build[@]}" --release -p dpfm-testkit
        "${build[@]}" --release -p dpfm-core --example view_budget
        ;;
    *) exit 2 ;;
esac
python3 -B scripts/chapter_portable.py "$1" /report.json
