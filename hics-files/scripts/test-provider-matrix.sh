#!/usr/bin/env bash
set -euo pipefail
umask 077
base=/var/tmp/dpfm
[[ -O $base && ! -L $base && $(findmnt -n -o FSTYPE -T "$base") == btrfs ]]
exec 9>"$base/qa.lock"
flock -w 240 9
export CARGO_TARGET_DIR="$base/target-base" TMPDIR="$base/tmp" CARGO_BUILD_JOBS=2
run=$(mktemp -d "$base/routes.XXXXXXXX")
echo "Provider matrix: $run"
for mode in gvfs native; do
    flags=()
    unset HICS_TEST_NO_SFTP
    if [[ $mode == gvfs ]]; then
        flags+=(--no-default-features)
        export HICS_TEST_NO_SFTP=1
    fi
    cargo tree --offline --locked -p hics-fm-app "${flags[@]}" >"$run/$mode.tree"
    if [[ $mode == gvfs ]]; then
        if grep -Eq 'russh(-sftp)? v' "$run/$mode.tree";then exit 1;fi
    else
        grep -q 'russh v' "$run/$mode.tree"
    fi
    cargo test --offline --locked -p hics-fm-storage "${flags[@]}" --lib --tests
    cargo build --offline --locked -p hics-fm-app "${flags[@]}"
    for lang in ru en;do
        QT_SCALE_FACTOR=1.25 python3 -B scripts/batch-rename-smoke.py --locale "$lang" --flow storage \
            --binary "$CARGO_TARGET_DIR/debug/hics-fm-app" --output "$run/$mode-$lang"
    done
done
