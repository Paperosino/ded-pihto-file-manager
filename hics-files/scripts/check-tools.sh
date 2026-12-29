#!/usr/bin/env bash
# REQ-ENG-174: every gate tool/image reference must be version-pinned.
set -euo pipefail
cd "$(dirname "$0")/.."
fail() { echo "check-tools: $*" >&2; exit 1; }
[[ -f Cargo.lock ]] || fail "Cargo.lock missing"
grep -q '^channel = "1\.99\.0"$' rust-toolchain.toml || fail "rust-toolchain must pin 1.99.0"
grep -q '^components = \["rustfmt", "clippy"\]$' rust-toolchain.toml || fail "toolchain components missing"
check_rust_version() {
  local tool=$1 executable=$2 version
  version=$("$executable" --version) || fail "cannot query $tool: $executable"
  [[ "$version" =~ ^"$tool 1.99.0 ("[^[:cntrl:]()]+")"$ ]] ||
    fail "expected $tool 1.99.0, got $version"
}
check_rust_version cargo cargo
check_rust_version rustc rustc
# Cargo prefers RUSTC over its build.rustc environment setting.
compiler=${RUSTC:-${CARGO_BUILD_RUSTC:-rustc}}
if [[ "$compiler" != rustc ]]; then
  check_rust_version rustc "$compiler"
fi
shopt -s nullglob
workflows=(../.github/workflows/*.{yml,yaml})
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
for manifest in Cargo.toml qa/{domain,loom,rust-contracts}/Cargo.toml experiments/yazi-backend/Cargo.toml fuzz/{,archive/,parsers/}Cargo.toml; do
  grep -Fxq 'rust-version = "1.99"' "$manifest" || fail "wrong MSRV in $manifest"
done
for workflow in ../.github/workflows/{chapter-portable,files-pr-core,files-supply}.yml; do
  grep -Fq 'rustup toolchain install 1.99.0 --profile minimal --component rustfmt,clippy' "$workflow" ||
    fail "rust 1.99.0 CI pin or components missing in $workflow"
done
selector='(rustup (toolchain install|run)[[:space:]]+|RUSTUP_TOOLCHAIN=|cargo[[:space:]]+\+)'
for workflow in "${workflows[@]}"; do
  case "${workflow##*/}" in
    files-fuzz.yml|files-quality.yml|files-contracts.yml|workspace-acceptance.yml)
      pin='nightly-2026-12-23' ;;
    *) pin='1.99.0' ;;
  esac
  if grep -Eo "${selector}[^[:space:]]+" "$workflow" |
      sed -E "s/^${selector}//" | grep -Fxv "$pin"; then
    fail "inconsistent Rust toolchain in $workflow"
  fi
done
grep -Fxq 'NIGHTLY = "nightly-2026-12-23"' scripts/quality_coverage.py || fail "coverage nightly pin missing"
grep -Rq 'nightly-2026-12-23' ../.github/workflows || fail "nightly date pin missing"
grep -Rq 'cargo-public-api --version 0\.53\.0' ../.github/workflows || fail "cargo-public-api pin missing"
grep -Rq "node-version: '22'" ../.github/workflows || fail "node version pin missing"
grep -Rq 'PySide6-Essentials==6\.10\.1\|PySide6-Essentials==6\.12\.1' ../.github/workflows || fail "PySide6 pin missing"
grep -Rq 'numpy==2\.2\.6' ../.github/workflows || fail "numpy pin missing"
grep -Rq 'Pillow==11\.3\.0' ../.github/workflows || fail "Pillow pin missing"
echo "PASS tools pinned rust=1.99.0 nightly=2026-12-23 public-api=0.53.0"
