#!/usr/bin/env bash
# Run under the normal QA lock, on disk. Do not change the host inotify limits.
set -euo pipefail
cd "$(dirname "$0")/.."
unset HICS_FM_WATCH_MODE
for level in debug info; do
    log=$(HICS_FM_LOG=$level cargo test --locked --offline --workspace --lib \
        independent_watch_ids_survive_fallback -- --nocapture 2>&1) || {
        printf '%s\n' "$log" >&2
        exit 1
    }
    printf '%s\n' "$log" | python3 -c '
import re, sys
log = sys.stdin.read()
if "independent_watch_ids_survive_fallback ... ok" not in log:
    sys.exit("watch test missing")
lines = [line for line in log.splitlines() if line.startswith("watch ")]
if sys.argv[1] == "debug":
    ids = [re.fullmatch(r"watch ([1-9][0-9]*): Inotify", line) for line in lines[:2]]
    if len(lines) != 3 or not all(ids) or ids[0][1] == ids[1][1]:
        sys.exit("two distinct inotify registrations required")
    if lines[2] != f"watch {ids[0][1]}: Polling":
        sys.exit("fallback changed identity")
elif lines:
    sys.exit("diagnostic emitted outside debug mode")
print("PASS watch diagnostics", sys.argv[1], lines)
' "$level"
done
