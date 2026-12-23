#!/usr/bin/env bash
set -euo pipefail
umask 077
app=$(realpath "$1")
out=$(realpath -m "$2")
mkdir "$out"
mkdir "$out/home"
g++ -shared -fPIC -o "$out/probe.so" qa/listing/delivery.cpp $(pkg-config --cflags --libs Qt6Quick)
python3 -B - "$out/home" <<'PY'
from pathlib import Path
import sys
for name, count in (("large", 5121), ("interrupt", 3100), ("small", 1)):
    folder = Path(sys.argv[1]) / name
    folder.mkdir()
    for i in range(count):
        (folder / f"item-{i:05}.txt").touch()
PY
run_listing() {
    local mode=$1
    shift
    mkdir -p "$out/$mode"/{run,config,data,state,cache}
    timeout 60 "$@" HOME="$out/home" FRAME="$out/$mode.png" XDG_RUNTIME_DIR="$out/$mode/run" \
 XDG_CONFIG_HOME="$out/$mode/config" XDG_CACHE_HOME="$out/$mode/cache" XDG_DATA_HOME="$out/$mode/data" \
 XDG_STATE_HOME="$out/$mode/state" TMPDIR="$out/$mode/run" PATH=/usr/bin LANG=ru_RU.UTF-8 \
 QT_QPA_PLATFORM=offscreen QT_QUICK_BACKEND=software LD_PRELOAD="$out/probe.so" "$app"
}
# Timing is measured outside ptrace. Exercise the synchronous fallback separately
# because io_uring submissions are not individual statx system calls.
run_listing view env -i
run_listing fallback strace -ff -qq -o "$out/access" -e trace=execve,getdents64,statx env -i HICS_FM_DISABLE_IO_URING=1
test -s "$out/fallback.png"
test -s "$out/view.png"

python3 -B - "$out" <<'PY'
from pathlib import Path
import sys
files = list(Path(sys.argv[1]).glob("access.*"))
gui = []
workers = 0
for trace in files:
    count = 0
    main = False
    for line in trace.read_text(errors="replace").splitlines():
        if line.startswith("execve(") and "hics-fm-app" in line and line.endswith("= 0"):
            main = True
        # The app disables process dumps. strace may expose only the path pointer.
        if (line.startswith("statx(") and "AT_STATX_DONT_SYNC" in line
                and "AT_SYMLINK_NOFOLLOW" in line and "AT_NO_AUTOMOUNT" in line):
            count += 1
    if main:
        gui.append(count)
    else:
        workers += count
if gui != [0] or workers < 1:
    sys.exit(f"listing thread attribution failed: gui={gui} workers={workers}")
print(f"MEASURE listing statx gui=0 workers={workers}")
for path in files:
    path.unlink()
PY

# Isolate the pre-swap assertion from ptrace and the timing run above.
g++ -shared -fPIC -o "$out/first.so" qa/listing/first.cpp $(pkg-config --cflags --libs Qt6Quick)
python3 -B qa/listing/first.py "$app" "$out/first.so"
