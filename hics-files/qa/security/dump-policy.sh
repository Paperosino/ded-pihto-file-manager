#!/usr/bin/env bash
set -euo pipefail
[[ $EUID != 0 ]]
trace=$(mktemp "${TMPDIR:?}/dump-policy.XXXXXXXX")
trap 'rm -f -- "$trace"' EXIT
strace -o "$trace" -e trace=prctl -- "$1" --places --json >/dev/null
awk '/^prctl\(PR_SET_DUMPABLE, SUID_DUMP_DISABLE\) += 0$/ {disabled=1}
     /^prctl\(PR_GET_DUMPABLE\) += 0 / && disabled {verified=1}
     END {exit !verified}' "$trace"
echo "PASS ordinary process disabled core dumps"
