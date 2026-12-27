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
        "${build[@]}" -p hics-fm-app
        ;;
    million)
        "${build[@]}" -p hics-fm-app
        ;;
    progress)
        "${build[@]}" -p hics-fm-app
        ;;
    services)
        "${build[@]}" -p hics-fm-backend-local -p hics-fm-vfs -p hics-fm-ops -p hics-fm-search \
            --example chapter_ops --example cache_latency --example chapter_index \
            --example attribute_pressure --example idle_acceptance
        ;;
    files)
        "${build[@]}" --release -p hics-fm-testkit
        "${build[@]}" --release -p hics-fm-core -p hics-fm-backend-local \
            --example mime_names --example uri_clone --example view_budget --example batch_preview_bench
        ;;
    *) exit 2 ;;
esac
python3 -B scripts/chapter_portable.py "$1" /report.json
