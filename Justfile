# Trusted local checkout. Optional hardware and network jobs are separate.
set shell := ["bash", "scripts/recipe-shell"]
export TMPDIR := env_var_or_default("TMPDIR", "/var/tmp/dpfm/tmp")
export CARGO_TARGET_DIR := env_var_or_default("CARGO_TARGET_DIR", justfile_directory() + "/target")

default:
    @just --list

quick:
    bash .githooks/pre-commit

check:
    bash scripts/workspace-acceptance.sh
    bash scripts/test-pseudolocale.sh

nightly:
    GITHUB_EVENT_NAME=schedule bash scripts/workspace-acceptance.sh

pseudo:
    cargo build --offline --locked -p dpfm-app
    bash scripts/test-pseudolocale.sh

network:
    bash scripts/test-gvfs.sh
    bash scripts/test-provider-matrix.sh
    HICS_NET_FULL=1 make test-net
    HICS_NET_ENFORCE=1 bash scripts/test-net-budget.sh

performance:
    mkdir -p "$TMPDIR"
    python3 -B scripts/test-perf-gate.py
    python3 -B scripts/perf_gate.py --check --baseline "${HICS_PERF_BASELINE:?set HICS_PERF_BASELINE}" > "$TMPDIR/t7.json"

palette-benchmark:
    mkdir -p "$TMPDIR"
    cargo build --offline --locked -p dpfm-app
    bash scripts/test-command-palette.sh "$CARGO_TARGET_DIR/debug/dpfm-app" "$(mktemp -d "$TMPDIR/palette.XXXXXXXX")" benchmark
