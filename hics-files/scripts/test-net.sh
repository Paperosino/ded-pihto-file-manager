#!/usr/bin/env bash
# Run from the Cargo workspace. Native fixtures only, no system mounts.
set -euo pipefail
umask 077
root=/var/tmp/dpfm
mkdir -p "$root"
[[ -O "$root" && ! -L "$root" ]]
case "$(findmnt -n -o FSTYPE -T "$root")" in
    tmpfs|ramfs|'') echo "Disk-backed QA directory required" >&2; exit 1 ;;
esac
exec 9>"$root/qa.lock"
flock -n 9 || { echo "QA build already running" >&2; exit 1; }
export TMPDIR="$root/tmp" CARGO_TARGET_DIR="$root/target-base"
export CARGO_BUILD_JOBS=2 PATH="/usr/lib/qt6/bin:$HOME/.cargo/bin:$PATH"
export HICS_SMB_PYTHON="${HICS_SMB_PYTHON:-$PWD/build/smb-runtime/bin/python3}"
unset HICS_GVFS_GUI_CASE PYTHONOPTIMIZE HICS_SFTP_LEAVE HICS_SFTP_GUI_CASE HICS_FM_DAV_RESTART_FIRST HICS_FM_DAV_FIXED HICS_SFTP_FREEZE
mkdir -p "$TMPDIR" "$CARGO_TARGET_DIR"
for dir in "$TMPDIR" "$CARGO_TARGET_DIR"; do
    [[ -O "$dir" && ! -L "$dir" && $(stat -c %d "$dir") == "$(stat -c %d "$root")" ]]
done
python3 -B -c 'import samba'
"$HICS_SMB_PYTHON" -I -B -c 'import smbprotocol'
docker info >/dev/null
run=$(mktemp -d "$root/net.XXXXXXXX")
echo "Network acceptance output: $run"
python3 -B scripts/test-smb-credits.py
python3 -B scripts/test-goa.py
cargo test --offline --locked -p hics-fm-storage --lib --tests --features network-acceptance
cargo build --offline --locked -p hics-fm-storage --example dav_tls
HICS_TRACE_RUNTIME=${HICS_NET_FULL:-0} python3 -B scripts/test-dav-tls.py
cargo build --offline --locked -p hics-fm-app
cargo build --offline --locked -p hics-fm-storage --example sftp_acceptance
sftp="$CARGO_TARGET_DIR/debug/examples/sftp_acceptance"
for lang in ru en; do
    options=()
    export QT_SCALE_FACTOR=1
    if [[ $lang == en ]]; then
        export QT_SCALE_FACTOR=1.25 HICS_FM_DAV_RESTART_FIRST=1 HICS_FM_DAV_FIXED=1
        options+=(--reduced-motion)
    fi
    for flow in nfs s3 smb ftp ftps gvfs-ftp gvfs-ftps gvfs-ftpis dav; do
        echo "Testing $flow ($lang)"
        python3 -B scripts/batch-rename-smoke.py --flow "$flow" --locale "$lang" \
            --binary "$CARGO_TARGET_DIR/debug/hics-fm-app" --output "$run/$flow-$lang" "${options[@]}"
    done
    HICS_SFTP_LANG="$lang" HICS_SFTP_GUI_CASE="$run/sftp-$lang" "$sftp"
    HICS_GVFS_GUI_CASE=1 HICS_SFTP_LANG="$lang" HICS_SFTP_GUI_CASE="$run/gvfs-$lang" "$sftp"
done
HICS_SFTP_LANG=en HICS_SFTP_GUI_CASE="$run/sftp-leave" HICS_SFTP_LEAVE=1 "$sftp"
"$sftp"
HICS_SFTP_FREEZE=1 "$sftp"
if [[ ${HICS_NET_FULL:-0} == 1 ]]; then
    : "${HICS_GVFS_MTP_PACKAGE:?Provide the matching gvfs-mtp package for the guest}"
    cargo run --offline --locked -p hics-fm-storage --example openssh_chunks
    cargo build --offline --locked -p hics-fm-storage --example s3_race
    HICS_TEST_MINIO=1 python3 -B scripts/batch-rename-smoke.py --flow s3 --locale en \
        --reduced-motion --binary "$CARGO_TARGET_DIR/debug/hics-fm-app" --output "$run/minio"
    flock -u 9
    bash scripts/test-mounted-network.sh
    HICS_NATIVE_ONLY=1 bash scripts/test-mounted-network.sh
    HICS_NATIVE_ONLY=2 bash scripts/test-mounted-network.sh
    HICS_NATIVE_ONLY=3 bash scripts/test-mounted-network.sh
    HICS_NATIVE_ONLY=5 bash scripts/test-mounted-network.sh
    HICS_NATIVE_ONLY=6 bash scripts/test-mounted-network.sh
    bash scripts/test-mtp-batch.sh
    bash scripts/test-bridge.sh
    echo "PASS: full network job including real MinIO and kernel NFS"
else
    echo "PASS: network acceptance (NFS command only)"
fi
