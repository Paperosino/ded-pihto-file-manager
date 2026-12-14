#!/usr/bin/env bash
# Count path accesses only inside the warm query, excluding indexing and cleanup.
set -euo pipefail
umask 077
cd "$(dirname "$0")/.."
base=/var/tmp/dpfm
export CARGO_TARGET_DIR="$base/target-base" TMPDIR="$base/tmp"
for dir in "$base" "$TMPDIR" "$CARGO_TARGET_DIR"; do
    [[ -O "$dir" && ! -L "$dir" && $(findmnt -n -o FSTYPE -T "$dir") != tmpfs ]]
done
exec 9>"$base/qa.lock"
flock -w 400 9
work=$(mktemp -d "$base/search-io.XXXXXXXX")
trap 'rm -rf -- "$work"' EXIT
bin=$(cargo test --offline --locked -p hics-fm-search --lib --no-run --message-format=json |
    python3 -c 'import json, sys
paths = [m["executable"] for m in map(json.loads, sys.stdin)
         if m.get("executable") and m["target"]["name"] == "hics_fm_search"]
binary, = paths
print(binary)')
trace() {
    strace -f -qq -s 4096 -e trace=%file -o "$work/trace" "$bin" --exact "$1" >"$work/result"
    grep -F 'test result: ok. 1 passed' "$work/result"
}
trace tests::warm_name_index_5000
awk '
    /start-query-marker/ && /O_CREAT/ { start++; active=1 }
    /end-query-marker/ && /O_CREAT/ && active { stop++; active=0 }
    /probe-target-/ { if (active) hits++; else fixture++ }
    END {
        if (start != 1 || stop != 1 || fixture < 5000 || hits) {
            print "invalid markers, missing fixture or target calls:", start, stop, fixture, hits+0
            exit 1
        }
    }
' "$work/trace"
echo 'PASS warm name index, 5000 matches, zero target path calls'
trace recent::tests::five_thousand_unobserved_targets
awk '/hics-unobserved-targets/ { exit 1 } END { if (!NR) exit 1 }' "$work/trace"
echo 'PASS recent files, 5000 entries, zero target path calls'
trace tests::full_text_open_budget
awk '
    /start-query-marker/ && /O_CREAT/ { start++; active=1 }
    /end-query-marker/ && /O_CREAT/ && active { stop++; active=0 }
    active && /statx\(/ && /probe-target-/ && /STATX_MNT_ID,/ { mount_queries++ }
    active && /openat2\(/ && /probe-target-/ { opens++ }
    END {
        if (start != 1 || stop != 1 || opens != 25 || mount_queries) {
            print "unexpected full text open or mount query count:", opens+0, mount_queries+0
            exit 1
        }
    }
' "$work/trace"
echo 'PASS 25 full text results, 25 verified opens including 20 snippets'
trace tests::resume_after_process_death
awk '
    /resume-start-marker/ && /O_CREAT/ { start++; active=1 }
    /resume-end-marker/ && /O_CREAT/ && active { stop++; active=0 }
    /level\/[ab]\/resume-/ { if (active) repeated++; else completed++ }
    active && /level\/c\/resume-/ { remaining++ }
    END {
        if (start != 1 || stop != 1 || completed < 1000 || repeated || !remaining) {
            print "bad checkpoint trace:", start, stop, completed, repeated+0, remaining+0
            exit 1
        }
    }
' "$work/trace"
echo 'PASS resumed scan processes remaining files without revisiting 1000 completed children'

# A bind mount shares st_dev with its parent. Only a mount-id boundary
# prevents walking into it. The mount dies with the isolated test process.
mkdir -p "$work/root/nested" "$work/outside"
printf needle > "$work/root/match.txt"
printf needle > "$work/outside/match-hidden.txt"
ln -s "$work/outside" "$work/root/alias"
HICS_TEST_SEARCH_PRIVATE_MOUNT="$work/root" unshare --user --map-root-user --mount --propagation private \
    bash -ec 'mount --bind "$1/outside" "$1/root/nested"; exec "$2" --exact acceptance::nested_mount_and_symlink_are_excluded' \
    bash "$work" "$bin" | tee "$work/mount.log"
grep -F 'test result: ok. 1 passed' "$work/mount.log"
