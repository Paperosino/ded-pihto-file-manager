#!/usr/bin/env bash
# Run under the project's serial QA lock with a private disk TMPDIR.
set -euo pipefail
umask 077
cd "$(dirname "$0")/.."
# Pin the fixture timezone. With TZ unset libc can recheck the system
# timezone on every date label refresh. Keep the syscall gate unfiltered.
export TZ=${TZ-Europe/Moscow}
export FILTER_BINARY=${CARGO_TARGET_DIR:?}/debug/hics-fm-app
work=$(mktemp -d "${TMPDIR:?}/filter-io.XXXXXXXX")
trap 'rm -rf -- "$work"' EXIT
export FILTER_TRACE="$work/trace"
cat >"$work/trace-app" <<'APP'
#!/usr/bin/env bash
exec strace -f -qq -s 256 -e trace=%file,write,writev -o "$FILTER_TRACE" "$FILTER_BINARY" "$@"
APP
chmod 700 "$work/trace-app"
HICS_FM_SMOKE_FILTER=1 python3 -B scripts/gui-smoke.py --binary "$work/trace-app" --output "$work/frame.png" | tee "$work/log"
grep -Fx FILTER_IO_BEGIN "$work/log"
grep -Fx FILTER_IO_END "$work/log"
# Some hosts expose only the pointer and length for write buffers. Match the
# unique pair of successful marker writes as well as checking captured stderr.
awk '
    /write\(2, .*[, ] 16\) += 16$/ { begin++; active=1; next }
    /write\(2, .*[, ] 14\) += 14$/ { end++; active=0; next }
    active && /(openat2?|statx|newfstatat|access)\(/ { print; hits++ }
    END { if (begin != 1 || end != 1 || active || hits) exit 1 }
' "$FILTER_TRACE"
echo "PASS filter edits without path lookups"
