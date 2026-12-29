#!/usr/bin/env bash
# REQ-OPS-941. Advance only wall time inside the isolated GUI process.
set -euo pipefail
umask 077
app=$(realpath "$1")
cli=$(realpath "$2")
root=$(realpath -m "$3")
mkdir "$root"
mkdir "$root"/{home,run,config,data,state,storage}
chmod 1777 "$root/storage"
export TMPDIR="$root/run"
python3 -B scripts/view_profile.py "$root/config"
cc -shared -fPIC -o "$root/later.so" -x c - <<'C'
#define _GNU_SOURCE
#include <time.h>
#include <unistd.h>
#include <sys/syscall.h>
int clock_gettime(clockid_t id, struct timespec *t) {
    int result = syscall(SYS_clock_gettime, id, t);
    if (!result && id == CLOCK_REALTIME) t->tv_sec += 25 * 3600;
    return result;
}
C
timeout 90 bwrap --die-with-parent --unshare-all --new-session --ro-bind /usr /usr \
    --symlink usr/lib /lib --ro-bind-try /lib64 /lib64 --ro-bind /etc /etc --proc /proc --dev /dev \
    --ro-bind "$app" /app --ro-bind "$cli" /cli --bind "$root" /work --chdir /work/home \
    --bind "$root/storage" /var/tmp --bind "$root/storage" /tmp \
    /usr/bin/env -i HOME=/work/home XDG_STATE_HOME=/work/state XDG_CONFIG_HOME=/work/config \
    XDG_CACHE_HOME=/work/cache XDG_DATA_HOME=/work/data XDG_RUNTIME_DIR=/work/run TMPDIR=/work/run \
    PATH=/usr/bin LANG=ru_RU.UTF-8 QT_QPA_PLATFORM=offscreen QT_QUICK_BACKEND=software python3 -B - <<'PY'
import json, os, signal, subprocess, time, zipfile
from pathlib import Path
src = Path.cwd() / "data.zip"
with zipfile.ZipFile(src, "w") as archive:
    archive.writestr("first", b"prefix")
    archive.writestr("last", b"damaged-entry")
src.write_bytes(src.read_bytes().replace(b"damaged-entry", b"Damaged-entry"))
result = subprocess.run(["/cli", "--op", "extract", src, Path.cwd()/"output", "--json"],
                        capture_output=True, timeout=15)
stages = list(Path.cwd().glob(".hics-extract-*.partial"))
if result.returncode != 1 or len(stages) != 1:
    raise RuntimeError((result.returncode, result.stdout[-500:], result.stderr[-500:]))
stage, = stages
if (stage/"first").read_bytes() != b"prefix":
    raise RuntimeError("no verified member")
foreign = Path(".hics-extract-" + "0"*32 + ".partial")
foreign.mkdir()
(foreign/"first").write_bytes(b"keep")
saved = Path("/work/data/Trash/files")/stage.name
def committed():
    journal = Path("/work/state/hics-fm/undo.jsonl")
    lines = journal.read_bytes().splitlines(keepends=True)
    if len(lines) < 6 or not lines[-1].endswith(b"\n"):
        return False
    begin, step, commit = map(json.loads, lines[-3:])
    return (begin.get("kind") == "trash" and begin["source"].endswith("/" + stage.name)
            and begin["op"] == step["op"] == commit["op"] and commit["k"] == "op.commit")

with subprocess.Popen(["/app"], env=dict(os.environ, LD_PRELOAD="/work/later.so")) as app:
    try:
        until = time.monotonic() + 55
        while not committed() and app.poll() is None and time.monotonic() < until:
            time.sleep(.05)
        info = saved.parent.parent/"info"/(stage.name + ".trashinfo")
        if not committed() or not info.is_file():
            raise RuntimeError("missing durable cleanup receipt or trash metadata")
        if stage.exists() or (saved/"first").read_bytes() != b"prefix" or (foreign/"first").read_bytes() != b"keep":
            raise RuntimeError("startup trash mismatch")
    finally:
        if app.poll() is None:
            app.send_signal(signal.SIGTERM)
        try:
            app.wait(timeout=6)
        except subprocess.TimeoutExpired:
            app.kill()
            raise
print("PASS GUI startup moved only expired journal-owned stage to trash")
PY
