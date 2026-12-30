#!/usr/bin/env bash
# The caller holds qa.lock on the disposable PR runner.
set -euo pipefail
: "${1:?chapter report path}" "${VFS_EXT4:?}" "${VFS_XFS:?}" "${VFS_TMPFS:?}"
report="${1%.json}-vfs.json"
[[ ! -e "$report" && ! -L "$report" ]] || exit 1
python3 -B scripts/test-vfs-budgets.py
cargo build --offline --locked --release -p hics-fm-backend-local --example vfs_budget --features vfs-budget
python3 -B scripts/vfs_budgets.py --report "$report"
