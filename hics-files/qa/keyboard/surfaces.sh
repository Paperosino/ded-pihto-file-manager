#!/usr/bin/env bash
# REQ-KBD-092/131, keyboard-only scenarios 12–22.
set -euo pipefail
umask 077
app=$(realpath "$1")
base=$(realpath -m "$2")
mkdir "$base"
mkdir "$base"/{home,run,storage}
chmod 1777 "$base/storage"
export TMPDIR="$base/run"
mkdir "$base/home/child" "$base/home/second"
printf "nested\n" >"$base/home/child/nested.txt"
printf "second\n" >"$base/home/second/other.txt"
python3 -B - "$base/home/sample.zip" <<'PY'
import sys, zipfile
with zipfile.ZipFile(sys.argv[1], "w") as archive:
    archive.writestr("inside.txt", "archived\n")
PY
probe=surfaces
modes=(12 13 14 15 16 17 18 19 20 21 22)
if [[ ${3:-} == bookmarks ]]; then
    probe=bookmarks
    modes=(edit reopen)
fi
g++ -shared -fPIC -o "$base/probe.so" "qa/keyboard/$probe.cpp" $(pkg-config --cflags --libs Qt6Quick Qt6Test)
for mode in "${modes[@]}"; do
    profile=$mode
    if [[ $mode == reopen ]]; then
        profile=edit
    else
        mkdir "$base/$mode" "$base/$mode"/{config,state,data,cache}
        python3 -B scripts/view_profile.py "$base/$mode/config"
    fi
    if [[ $mode == edit ]]; then
        python3 -B qa/keyboard/bookmarks.py "$base" prepare
    fi
    if [[ $mode == 19 ]]; then
        python3 -B - "$base/home/child/nested.txt" "$base/19-tags-before" <<'PY'
import os, sys
raw = os.getxattr(sys.argv[1], "user.xdg.tags")
if raw != b"keyboard-tag":
    sys.exit(f"missing prior tag before rejection: {raw!r}")
open(sys.argv[2], "wb").write(raw)
PY
    fi
    if [[ $mode == 21 ]]; then
        mkdir -p "$base/$mode/config/hics-fm"
        cat >"$base/$mode/config/hics-fm/bookmarks.toml" <<'TOML'
version = 1
[[bookmark]]
id = "missing"
uri = "file:///work/missing"
label = "Missing"
icon = "folder"
order = 10
TOML
    fi
    # Keep the QA lock in the coordinator, never in the application or its workers.
    timeout 60 bwrap --die-with-parent --unshare-all --new-session --ro-bind /usr /usr --ro-bind-try /var/cache/fontconfig /var/cache/fontconfig \
        --symlink usr/lib /lib --symlink usr/lib /lib64 --ro-bind /etc /etc --proc /proc --dev /dev \
        --ro-bind "$app" /app --ro-bind "$base/probe.so" /probe.so --bind "$base" /work \
        --bind "$base/storage" /var/tmp --bind "$base/storage" /tmp --chdir /work/home \
        /usr/bin/env -i HOME=/work/home CASE="$mode" XDG_STATE_HOME=/work/"$profile"/state \
        XDG_CACHE_HOME=/work/"$profile"/cache XDG_CONFIG_HOME=/work/"$profile"/config XDG_DATA_HOME=/work/"$profile"/data XDG_RUNTIME_DIR=/work/run TMPDIR=/work/run \
        PATH=/usr/bin LANG=en_US.UTF-8 QT_QPA_PLATFORM=offscreen QT_QUICK_BACKEND=software LD_PRELOAD=/probe.so /app 9>&- \
        >"$base/$mode.log" 2>&1 || { tail -20 "$base/$mode.log" >&2; exit 1; }
    if grep -E 'hics-fm-qml:|Ambiguous shortcut' "$base/$mode.log" >&2; then
        exit 1
    fi
    if [[ $probe == bookmarks ]]; then
        python3 -B qa/keyboard/bookmarks.py "$base" "$mode"
        continue
    fi
    if [[ $mode == 12 ]]; then
        grep -E "^PASS properties Tab " "$base/$mode.log"
    fi
    if [[ $mode == 22 ]]; then
        python3 -B - "$base/$mode/config/hics-fm/bookmarks.toml" <<'PY'
import sys, tomllib
with open(sys.argv[1], "rb") as handle:
    rows = tomllib.load(handle).get("bookmark", [])
if not any(str(row.get("uri", "")).startswith("archive:///work/home/sample.zip") and
           row.get("label") for row in rows):
    sys.exit(f"archive bookmark missing: {rows!r}")
print("PASS 22 archive bookmark stored by keyboard")
PY
    fi
    if [[ $mode == 21 ]]; then
        python3 -B - "$base/$mode/config/hics-fm/bookmarks.toml" <<'PY'
import sys, tomllib
with open(sys.argv[1], "rb") as handle:
    rows = tomllib.load(handle).get("bookmark", [])
if not any(row.get("uri") == "file:///work/missing" and
           row.get("label") == "Missing" for row in rows):
    sys.exit(f"unavailable bookmark was removed: {rows!r}")
print("PASS 21 unavailable bookmark kept in bookmarks.toml")
PY
    fi
    if [[ $mode == 19 ]]; then
        python3 -B - "$base" <<'PY'
import os, sys
path = os.path.join(sys.argv[1], "home/child/nested.txt")
before = open(os.path.join(sys.argv[1], "19-tags-before"), "rb").read()
after = os.getxattr(path, "user.xdg.tags")
if after != before:
    sys.exit(f"invalid tag changed storage: {before!r} -> {after!r}")
print("PASS 19 invalid tag left tags unchanged")
PY
    fi
    if [[ $mode == 18 ]]; then
        python3 -B - "$base" <<'PY'
import json, os, sys
path = os.path.join(sys.argv[1], "home/child/nested.txt")
try:
    raw = os.getxattr(path, "user.hics.fields")
except OSError as error:
    sys.exit(f"custom field xattr missing after keyboard edit: {error}")
try:
    fields = json.loads(raw.decode())
except ValueError as error:
    sys.exit(f"custom field xattr is not JSON: {raw!r}: {error}")
if fields.get("custom") != "5":
    sys.exit(f"custom field not saved via keyboard: {fields!r}")
print("PASS 18 custom field xattr contains custom=5")
PY
    fi
    if [[ $mode == 17 ]]; then
        python3 -B - "$base" <<'PY'
import os, sys
path = os.path.join(sys.argv[1], "home/child/nested.txt")
try:
    raw = os.getxattr(path, "user.xdg.tags")
except OSError as error:
    sys.exit(f"tag xattr missing after keyboard edit: {error}")
tags = [item.strip() for item in raw.decode().split(",") if item.strip()]
if "keyboard-tag" not in tags:
    sys.exit(f"tag not saved via keyboard: {raw!r}")
print("PASS 17 tag xattr contains keyboard-tag")
PY
    fi
    grep -E "^PASS $mode " "$base/$mode.log"
done
