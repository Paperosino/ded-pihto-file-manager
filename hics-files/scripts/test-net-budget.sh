#!/usr/bin/env bash
# Isolated local baselines. Use HICS_NET_ENFORCE=1 on reference hardware.
set -euo pipefail
umask 077
base=/var/tmp/dpfm
mkdir -p "$base"
[[ -O "$base" && ! -L "$base" ]]
case "$(findmnt -n -o FSTYPE -T "$base")" in tmpfs|ramfs|'') exit 1;; esac
exec 9>"$base/qa.lock"
flock -n 9 || { echo 'QA already running' >&2; exit 1; }
export TMPDIR="$base/tmp" CARGO_TARGET_DIR="$base/target-base" CARGO_BUILD_JOBS=2
export PATH="/usr/lib/qt6/bin:$HOME/.cargo/bin:$PATH"
mkdir -p "$TMPDIR" "$CARGO_TARGET_DIR"
for dir in "$TMPDIR" "$CARGO_TARGET_DIR"; do
    [[ -O "$dir" && ! -L "$dir" && $(stat -c %d "$dir") == "$(stat -c %d "$base")" ]]
done
export HICS_SMB_PYTHON="${HICS_SMB_PYTHON:-$PWD/build/smb-runtime/bin/python3}"
python3 -B -c 'import samba, minio'
"$HICS_SMB_PYTHON" -I -B -c 'import smbprotocol'
python3 -B scripts/test-net-metrics.py
docker info >/dev/null
run=$(mktemp -d "$base/budget.XXXXXXXX")
echo "Network measurements in $run"
cargo build --offline --locked -p hics-fm-app
cargo build --offline --locked -p hics-fm-storage --example sftp_acceptance --example jump_acceptance --example network_budget --example dav_tls --example s3_race
cargo run --offline --locked -p hics-fm-storage --example openssh_chunks
python3 -B scripts/test-dav-tls.py
cargo build --release --features network-acceptance --offline --locked -p hics-fm-storage --example network_budget
export HICS_NET_BENCH=1 HICS_TEST_MINIO=1 HICS_BENCH_RELEASE=1
bash scripts/test-net-latency.sh | tee "$run/latency.log"
python3 -B scripts/test-transfer-budget.py | tee "$run/ftp-dav.log"
for scheme in smb s3; do
    python3 -B scripts/batch-rename-smoke.py --flow "$scheme" --locale ru \
        --binary "$CARGO_TARGET_DIR/debug/hics-fm-app" --output "$run/$scheme" | tee "$run/$scheme.log"
done

# The mounted jobs acquire the same QA lock themselves.
flock -u 9
HICS_NFS_BENCH=1 HICS_GVFS_MTP_PACKAGE= HICS_SSHFS_PACKAGE= bash scripts/test-mounted-network.sh | tee "$run/nfs.log"
: "${HICS_GVFS_MTP_PACKAGE:?Provide the matching gvfs-mtp package for the guest}"
HICS_NATIVE_ONLY=4 bash scripts/test-mounted-network.sh | tee "$run/mtp.log"
