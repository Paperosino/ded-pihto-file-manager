#!/usr/bin/env bash
# Keep the functional assertions and measurements in the same release executables.
set -euo pipefail
for example in uri_clone batch_preview_bench selection_budget row_ownership; do
    package=hics-fm-core
    if [[ $example == row_ownership ]]; then
        package=hics-fm-backend-local
    fi
    cargo run --quiet --locked --offline --release -p "$package" --example "$example"
done
