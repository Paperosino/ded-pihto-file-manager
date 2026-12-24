#!/bin/sh
# Inspect usage only. Old machine-specific scratch paths may belong to other users.
set -eu
root=$(CDPATH='' cd -- "$(dirname -- "$0")/.." && pwd -P)
df -h "$root"
for dir in "$root/hics-files/target" "$root/.backend-local-sandbox"; do
    if [ -d "$dir" ]; then du -sh "$dir"; fi
done
printf '%s\n' 'No files removed. To clean Cargo build artifacts, review CARGO_TARGET_DIR and run cargo clean from hics-files.'
