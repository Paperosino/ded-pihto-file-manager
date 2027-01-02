#!/usr/bin/env bash
# Check the actual restored row as well as the external fixture change.
set -euo pipefail
base=$1
test "$(grep -c '^PASS missing tab route=' "$base/preview.log")" = 1
grep -Ex 'PASS missing tab route=(empty|cached)' "$base/preview.log"
marker="PASS tab recovery close reopen missing history focus row=file:///work/home/child stale=0"
test "$(grep -c '^PASS tab recovery ' "$base/preview.log")" = 1
grep -Fx "$marker" "$base/preview.log"
test -f "$base/moved/sentinel"
test ! -e "$base/gone"
