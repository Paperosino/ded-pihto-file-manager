#!/bin/sh
# REQ-ENG-045: Rust test names must read as behavioral assertions, not
# requirement numbers or test_ labels. Python unittest methods are intentionally
# outside this scan because unittest discovery requires the test_ prefix.
set -eu
cd "$(dirname "$0")/.."
if grep -rEn 'fn (test_|c[0-9]+_)' crates --include='*.rs'; then
  echo 'check-test-names: FAIL: numeric or test_ Rust test name' >&2
  exit 1
fi
echo 'check-test-names: PASS (Rust tests; Python unittest test_ exception documented)'
