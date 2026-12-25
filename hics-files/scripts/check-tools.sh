#!/usr/bin/env bash
# REQ-ENG-174: every gate tool/image reference must be version-pinned.
set -euo pipefail
cd "$(dirname "$0")/.."
fail() { echo "check-tools: $*" >&2; exit 1; }
[[ -f Cargo.lock ]] || fail "Cargo.lock missing"
grep -q '^channel = "1\.85\.0"$' rust-toolchain.toml || fail "rust-toolchain must pin 1.85.0"
grep -q '^components = \["rustfmt", "clippy"\]$' rust-toolchain.toml || fail "toolchain components missing"
shopt -s nullglob
workflows=(../.github/workflows/*.yml)
(( ${#workflows[@]} > 0 )) || fail "workflows missing"
for workflow in "${workflows[@]}"; do
  if grep -Eq 'runs-on:.*(latest|main|master)' "$workflow"; then fail "floating runner image in $workflow"; fi
  if grep -Eq 'uses:.*@(main|master|latest)' "$workflow"; then fail "floating action in $workflow"; fi
  if grep -Eq 'pip install[^#]*$' "$workflow"; then
    if grep -E 'pip install' "$workflow" | grep -vq '=='; then fail "unpinned pip package in $workflow"; fi
  fi
  if grep -q 'actions/setup-python@' "$workflow"; then
    grep -q 'python-version:' "$workflow" || fail "python version missing in $workflow"
  fi
done
grep -Rq 'rustup toolchain install 1\.85\.0' ../.github/workflows || fail "rust 1.85.0 CI pin missing"
grep -Rq 'nightly-2026-12-23' ../.github/workflows || fail "nightly date pin missing"
grep -Rq 'cargo-public-api --version 0\.53\.0' ../.github/workflows || fail "cargo-public-api pin missing"
grep -Rq "node-version: '22'" ../.github/workflows || fail "node version pin missing"
grep -Rq 'PySide6-Essentials==6\.10\.1\|PySide6-Essentials==6\.12\.1' ../.github/workflows || fail "PySide6 pin missing"
grep -Rq 'numpy==2\.2\.6' ../.github/workflows || fail "numpy pin missing"
grep -Rq 'Pillow==11\.3\.0' ../.github/workflows || fail "Pillow pin missing"
echo "PASS tools pinned rust=1.85.0 nightly=2026-12-23 public-api=0.53.0"
