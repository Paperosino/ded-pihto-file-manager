#!/usr/bin/env bash
set -euo pipefail
# With no_new_privs fusermount3 cannot use its setuid bit. Isolate only
# this fixture so the workspace tests retain their real supplementary groups.
if [[ ${3:-} != --private-mount ]] && grep -Eq '^NoNewPrivs:[[:space:]]+1$' /proc/self/status; then
    exec unshare --user --map-current-user --mount --propagation private --keep-caps \
        bash "$0" "$1" "$2" --private-mount
fi
binary=$(realpath "$1")
base=$(realpath -m "$2")
umask 077
mkdir "$base"
cc -Wall -Wextra -Werror qa/interaction/casefs.c -o "$base/fs" $(pkg-config --cflags --libs fuse3)
g++ -shared -fPIC -o "$base/probe.so" qa/interaction/case.cpp $(pkg-config --cflags --libs Qt6Quick Qt6Test)
cd "$base"
mkdir home run config cache data state
printf abc >payload
./fs -s -f home &
pid=$!
cleanup(){
    if mountpoint -q home; then fusermount3 -u home; fi
    if kill -0 "$pid" 2>/dev/null; then kill "$pid"; fi
    wait "$pid" || true
}
trap cleanup EXIT
python3 - <<'PY'
import os,time
end=time.monotonic()+5
while not os.path.ismount("home"):
    if time.monotonic()>end:raise SystemExit("test mount not ready")
    time.sleep(.05)
if not os.path.samefile("home/sample","home/Sample"):raise SystemExit("case alias missing")
PY
(
    cd home
    timeout 18 env -i HOME="$PWD" XDG_CONFIG_HOME="$base/config" XDG_STATE_HOME="$base/state" \
      XDG_DATA_HOME="$base/data" XDG_CACHE_HOME="$base/cache" XDG_RUNTIME_DIR="$base/run" \
      TMPDIR="$base/run" PATH=/usr/bin LANG=en_US.UTF-8 CUDA_CACHE_PATH="$base/cache" \
      QT_QPA_PLATFORM=offscreen QT_QUICK_BACKEND=software LD_PRELOAD="$base/probe.so" "$binary"
)
test "$(ls -A home)" = sample
cmp payload home/sample
echo 'PASS exact new spelling and original contents'
