#!/usr/bin/env bash
# REQ-KBD-092. Separate profiles prevent session restoration between scenarios.
set -euo pipefail
umask 077
app=$(realpath "$1")
base=$(realpath -m "$2")
mkdir "$base"
export TMPDIR="$base"
g++ -shared -fPIC -o "$base/probe.so" qa/keyboard/routes.cpp $(pkg-config --cflags --libs Qt6Quick Qt6Test)
failed=0
cases=(7 20 17 18 19 8 25 26 27)
if [[ ${3:-} == publication ]]; then
    cases=(25 26 17 27)
elif [[ ${3:-} == bytes ]]; then
    cases=(27)
elif [[ ${3:-} == ancestors ]]; then
    cases=(21 22)
elif [[ ${3:-} == paste-modes ]]; then
    cases=(28 29 30)
elif [[ ${3:-} == transfers ]]; then
    cases=(23 24)
elif [[ ${3:-} == pause || ${3:-} == cancel-paused ]]; then
    cases=(23)
elif [[ ${3:-} == keep ]]; then
    cases=(24)
elif [[ ${3:-} == conflict ]]; then
    cases=(20)
fi
for mode in "${cases[@]}"; do
    fixture="$base/$mode"
    mkdir -p "$fixture"/{home,run,cache,config,data,state,storage,dest,move,occupied}
    chmod 1777 "$fixture/storage"
    python3 -B scripts/view_profile.py "$fixture/config"
    if (( mode == 23 )); then
        python3 -B - "$fixture/home" <<'PYTHON'
import pathlib, sys
for index in range(512):
    (pathlib.Path(sys.argv[1]) / f"payload-{index:04}.bin").write_bytes(index.to_bytes(2, "big") * 8192)
PYTHON
    elif (( mode == 27 )); then
        printf 'source' >"$fixture/home/"$'\xff\xfe'
    elif (( mode == 24 )); then
        for n in {00..99}; do
            printf 'new%s' "$n" >"$fixture/home/$n.txt"
            printf 'old%s' "$n" >"$fixture/dest/$n.txt"
        done
    elif (( mode == 21 || mode == 22 || (mode >= 28 && mode <= 30) )); then
        mkdir -p "$fixture/home/p/q"
        printf 'source' >"$fixture/home/p/q/a"
    else
        printf 'source' >"$fixture/home/a"
    fi
    scenario=$mode
    marker="PASS keyboard $mode"
    if [[ ${3:-} == cancel-paused ]]; then
        scenario=cancel-paused
        marker="PASS keyboard cancel-paused stable files and partial report"
    fi
    if (( mode == 27 )); then
        marker="PASS byte publication copy"
    fi
    if (( mode == 25 || mode == 26 )); then
        target=dest
        action=copy
        if (( mode == 26 )); then target=move; action=move; fi
        marker="PASS batch publication $action"
        printf 'second' >"$fixture/home/z"
        printf 'untouched' >"$fixture/$target/m"
        stat -c '%i' "$fixture/home/a" "$fixture/home/z" "$fixture/$target/m" >"$base/$mode.before"
    fi
    if (( mode >= 17 && mode <= 19 )); then
        printf 'second' >"$fixture/home/b"
        printf 'third' >"$fixture/home/отчёт"
    fi
    printf 'old' >"$fixture/occupied/a"
    timeout 60 bwrap --die-with-parent --unshare-all --new-session --ro-bind /usr /usr --ro-bind-try /var/cache/fontconfig /var/cache/fontconfig \
        --symlink usr/lib /lib --symlink usr/lib /lib64 --ro-bind /etc /etc --proc /proc --dev /dev \
        --ro-bind "$app" /app --ro-bind "$base/probe.so" /probe.so --bind "$fixture" /work \
        --bind "$fixture/storage" /var/tmp --bind "$fixture/storage" /tmp --chdir /work/home \
        /usr/bin/env -i HOME=/work/home CASE="$scenario" XDG_STATE_HOME=/work/state \
        XDG_CACHE_HOME=/work/cache XDG_CONFIG_HOME=/work/config XDG_DATA_HOME=/work/data XDG_RUNTIME_DIR=/work/run TMPDIR=/work/run \
        PATH=/usr/bin LANG=en_US.UTF-8 QT_QPA_PLATFORM=offscreen QT_QUICK_BACKEND=software LD_PRELOAD=/probe.so /app \
        >"$base/$mode.log" 2>&1 || { tail -5 "$base/$mode.log" >&2; failed=1; continue; }
    if (( mode == 23 )); then
        python3 -B - "$fixture" "$base/$mode.log" <<'PYTHON'
import pathlib, re, stat, sys
root = pathlib.Path(sys.argv[1])
records = re.findall(r"^paused=(\d+) copied=(\d+) processed=(\d+)$",
                     pathlib.Path(sys.argv[2]).read_text(errors="replace"), re.M)
if len(records) != 1:
    sys.exit("missing or duplicate cancellation counts")
paused, copied, processed = map(int, records[0])
if not 256 <= paused <= processed < 512 or not 0 < copied <= processed <= copied + 1:
    sys.exit("invalid cancellation counts")
expected = {f"payload-{i:04}.bin": i.to_bytes(2, "big") * 8192 for i in range(512)}
for folder in ("home", "dest"):
    files = {}
    for path in (root / folder).iterdir():
        info = path.lstat()
        if not stat.S_ISREG(info.st_mode) or info.st_nlink != 1 or info.st_size != 16384:
            sys.exit(f"invalid payload: {path.name}")
        files[path.name] = path.read_bytes()
    if folder == "home" and files != expected:
        sys.exit("source changed")
    if folder == "dest" and not (len(files) == copied and files.items() <= expected.items()):
        sys.exit("unexpected partial copy")
PYTHON
    fi
    if (( mode == 24 )); then
        python3 -B - "$fixture" <<'PYTHON'
import pathlib, sys
root = pathlib.Path(sys.argv[1])
source = {f"{i:02}.txt": f"new{i:02}".encode() for i in range(100)}
target = {f"{i:02}.txt": f"old{i:02}".encode() for i in range(100)}
target.update({f"{i:02} (2).txt": f"new{i:02}".encode() for i in range(100)})
for folder, expected in (("home", source), ("dest", target)):
    if {p.name: p.read_bytes() for p in (root / folder).iterdir()} != expected:
        sys.exit(f"unexpected files in {folder}")
PYTHON
    fi
    if (( mode == 25 || mode == 26 )); then
        python3 -B qa/keyboard/publication.py "$fixture" "$action"
    fi
    if (( mode == 27 )); then
        python3 -B - "$fixture" <<'PYTHON'
import os, stat, sys
identities = set()
for folder in (b"home", b"dest"):
    directory = os.path.join(os.fsencode(sys.argv[1]), folder)
    if os.listdir(directory) != [b"\xff\xfe"]:
        sys.exit("raw basename was changed")
    path = os.path.join(directory, b"\xff\xfe")
    info = os.lstat(path)
    if not stat.S_ISREG(info.st_mode) or info.st_nlink != 1:
        sys.exit("invalid file type or link count")
    identities.add((info.st_dev, info.st_ino))
    with open(path, "rb") as stream:
        if stream.read(7) != b"source":
            sys.exit("raw-name copy contents changed")
if len(identities) != 2:
    sys.exit("copy aliases source")
PYTHON
    fi
    if [[ $(grep -Fxc "$marker" "$base/$mode.log") != 1 ]]; then
        echo "Expected exactly one $marker" >&2
        failed=1
        continue
    fi
    if grep -E 'hics-fm-qml:|Ambiguous shortcut' "$base/$mode.log" >&2; then
        failed=1
        continue
    fi
    printf '%s\n' "$marker"
done
exit "$failed"
