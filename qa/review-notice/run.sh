#!/usr/bin/env bash
set -euo pipefail
binary=$1
out=$2
probe() {
    local kind=$1 scenario=$2 mode=$3
    shift 3
    python3 -B scripts/gui-crossfs-move.py --binary "$binary" --output "$out/$kind-$scenario" --kind "$kind" --notice "$mode" "$@"
    echo "PASS review notice $kind $scenario"
}
for kind in file empty directory; do
    probe "$kind" open open
    probe "$kind" restore open --restore
    probe "$kind" purge open --purge
done
for mode in dismiss expired blocked; do probe file "$mode" "$mode"; done
probe directory denied denied --deny-hardlink
probe file history open --history
