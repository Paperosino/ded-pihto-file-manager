#!/usr/bin/env bash
# REQ-KBD-001 §13 #107. Only create disposable files in a fresh sandbox.
set -euo pipefail
umask 077
app=$(realpath -e "$1")
base=$(realpath -m "$2")
mkdir "$base"
export TMPDIR="$base"
g++ -std=c++20 -Wall -Wextra -Werror -shared -fPIC -o "$base/probe.so" qa/keyboard/danger-confirm.cpp \
    $(pkg-config --cflags --libs Qt6Quick Qt6Test)
for mode in cancel swap return enter; do
    dir="$base/$mode"
    mkdir -p "$dir"/{home,run,cache,config,data,state,storage}
    chmod 1777 "$dir/storage"
    python3 -B scripts/view_profile.py "$dir/config" --name-order
    printf original > "$dir/home/a.test"
    printf sentinel > "$dir/home/b.test"
    log="$base/$mode.log"
    timeout 60 bwrap --die-with-parent --unshare-all --new-session --cap-drop ALL \
        --ro-bind /usr /usr --ro-bind-try /var/cache/fontconfig /var/cache/fontconfig \
        --symlink usr/lib /lib --symlink usr/lib /lib64 --ro-bind /etc /etc --proc /proc --dev /dev \
        --ro-bind "$app" /app --ro-bind "$base/probe.so" /probe.so --bind "$dir" /work \
        --bind "$dir/storage" /var/tmp --bind "$dir/storage" /tmp --chdir /work/home \
        /usr/bin/env -i HOME=/work/home CASE="$mode" XDG_STATE_HOME=/work/state \
        XDG_CACHE_HOME=/work/cache XDG_CONFIG_HOME=/work/config XDG_DATA_HOME=/work/data \
        XDG_RUNTIME_DIR=/work/run TMPDIR=/work/run PATH=/usr/bin LANG=en_US.UTF-8 \
        QT_QPA_PLATFORM=offscreen QT_QUICK_BACKEND=software LD_PRELOAD=/probe.so /app \
        >"$log" 2>&1 || { tail -30 "$log" >&2; exit 1; }
    python3 -B - "$dir" "$log" "$mode" <<'PY'
from pathlib import Path
import sys
root, log, mode = Path(sys.argv[1]), Path(sys.argv[2]), sys.argv[3]
lines = log.read_text().splitlines()
if ([s for s in lines if s.startswith("PASS danger-confirm ")] != ["PASS danger-confirm " + mode]
        or any("hics-fm-qml:" in s or "Ambiguous shortcut" in s or s.startswith("FAIL ") for s in lines)):
    raise SystemExit(f"invalid probe log {log}")
expected = {"b.test": b"sentinel"}
if mode == "cancel":
    expected["a.test"] = b"original"
if mode == "swap":
    expected["a.test"] = b"replacement"
    if (root / "saved").read_bytes() != b"original":
        raise SystemExit("original lost")
files = list((root / "home").iterdir())
if any(p.is_symlink() for p in files) or {p.name: p.read_bytes() for p in files} != expected:
    raise SystemExit(f"incorrect disk result for {mode}")
for folder in ("files", "info"):
    if any((root / "data/Trash" / folder).glob("*")):
        raise SystemExit("unexpected trash operation")
PY
done
echo 'PASS keyboard danger-confirm cancel swap return enter'
