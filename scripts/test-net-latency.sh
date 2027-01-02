#!/usr/bin/env bash
# Invoked under the budget job's QA lock. Never change host routing or qdiscs.
set -euo pipefail
export HICS_LATENCY_ROOT
HICS_LATENCY_ROOT=$(mktemp -d /var/tmp/dpfm/latency.XXXXXXXX)
for profile in lan wan slow; do
    HICS_BENCH_PROFILE="$profile" unshare --user --map-current-user --keep-caps --net bash -ec '
        ip link set lo up
        case "$HICS_BENCH_PROFILE" in
            lan) delay=2500us ;;
            wan) delay=30ms ;;
            slow) delay=200ms ;;
            *) exit 2 ;;
        esac
        tc qdisc add dev lo root netem limit 10000 delay "$delay"
        tc qdisc show dev lo
        if [[ $HICS_BENCH_PROFILE == slow ]]; then
            python3 -B scripts/test-smb-credits.py
            python3 -B scripts/test-dav-tls.py
            exit
        fi
        HICS_SFTP_LANG=en HICS_SFTP_GUI_CASE="$HICS_LATENCY_ROOT/$HICS_BENCH_PROFILE" "$CARGO_TARGET_DIR/debug/examples/sftp_acceptance"
        python3 -B scripts/test-dav-tls.py
        HICS_NET_BENCH=1 HICS_BENCH_RELEASE=1 python3 -B scripts/test-jumps.py
    '
done
