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
trace tests::warm_name_index_batches_five_thousand_entries
awk '
    /start-query-marker/ && /O_CREAT/ { start++; active=1 }
    /end-query-marker/ && /O_CREAT/ && active { stop++; active=0 }
    active && /probe-target-/ && /openat2\(/ && /O_PATH/ && /RESOLVE_NO_XDEV/ { pins++; next }
    active && /faccessat2\(/ && /\/proc\/self\/fd\// { checks++ }
    /probe-target-/ { if (active) hits++; else fixture++ }
    END {
        if (start != 1 || stop != 1 || fixture < 5000 || hits || pins != 5000 || checks != 5000) {
            print "invalid markers, missing fixture or target calls:", start, stop, fixture, hits+0, pins+0, checks+0
            exit 1
        }
    }
' "$work/trace"
echo 'PASS warm name index, 5000 access checks, no per-result stat or data open'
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
    active && /openat2\(/ && /O_PATH/ && /RESOLVE_NO_XDEV/ && /level\/[abc]\/resume-/ {
        split($0, part, "\"")
        if (/unfinished/) pending[$1]=1
        else if ($NF !~ /^[0-9]+$/) bad++
        pinned[part[2]]++
        next
    }
    active && /openat2 resumed/ && pending[$1] { if ($NF !~ /^[0-9]+$/) bad++; delete pending[$1] }
    active && /faccessat2\(/ && /\/proc\/self\/fd\// { checks++ }
    /level\/[ab]\/resume-/ { if (active) repeated++; else completed++ }
    active && /level\/c\/resume-/ { remaining++ }
    END {
        # All rows need one visibility check. Only the unfinished suffix after
        # the checkpoint cursor also needs a fresh descriptor for metadata.
        for (i=0; i<500; i++) {
            if (pinned[sprintf("level/a/resume-%04d",i)] != 1 ||
                pinned[sprintf("level/b/resume-%04d",i)] != 1) bad++
            count=pinned[sprintf("level/c/resume-%04d",i)]
            if (count == 2) suffix++
            else if (count != 1 || suffix) bad++
        }
        if (start != 1 || stop != 1 || completed < 1000 || checks != 1500 ||
            repeated || !remaining || !suffix || bad || length(pending) || length(pinned) != 1500) {
            print "bad checkpoint trace:", start, stop, completed, repeated+0, remaining+0, checks+0, suffix+0, bad+0
            exit 1
        }
    }
' "$work/trace"
echo 'PASS resumed scan processes remaining files without rescanning 1000 completed children, all 1500 permissions checked'

# A bind mount shares st_dev with its parent. Only a mount-id boundary
# prevents walking into it. The mount dies with the isolated test process.
mkdir -p "$work/root/nested" "$work/outside"
printf needle > "$work/root/match.txt"
printf needle > "$work/outside/match-hidden.txt"
ln -s "$work/outside" "$work/root/alias"
HICS_TEST_SEARCH_PRIVATE_MOUNT="$work/root" unshare --user --map-root-user --mount --propagation private \
    bash -ec 'mount --bind "$1/outside" "$1/root/nested"; exec "$2" --exact execution::tests::nested_mount_and_symlink_are_excluded' \
    bash "$work" "$bin" | tee "$work/mount.log"
grep -F 'test result: ok. 1 passed' "$work/mount.log"

# The negative EXIF fixture also includes an ordinary document. Both the
# name catalog and the content catalog have to return a positive result.
strace -f -qq -e trace=network -o "$work/network" "$bin" --exact \
    execution::tests::binary_exif_is_not_full_text --nocapture >"$work/privacy" 2>&1
grep -F 'test result: ok. 1 passed' "$work/privacy"
if grep -Eq '(socket|connect|sendto|sendmsg|sendmmsg)\(' "$work/network"; then
    echo 'Unexpected network syscall in local index search' >&2
    exit 1
fi
if grep -F -e "$HOME/" -e "$TMPDIR/" -e 'photo.jpg' -e 'GPSsecretmarker' "$work/privacy" >/dev/null; then
    echo 'Search output disclosed a path or the fixture marker' >&2
    exit 1
fi
echo 'PASS isolated name and content queries, no provider connection, no fixture path in logs'
