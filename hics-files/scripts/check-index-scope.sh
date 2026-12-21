#!/usr/bin/env bash
set -euo pipefail
cargo build --offline --locked -p hics-fm-search --example idle_acceptance
exec python3 -B scripts/idle-acceptance.py
