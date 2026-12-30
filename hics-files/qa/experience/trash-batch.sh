#!/usr/bin/env bash
# H10. Isolated three-step restore with conflict and retry.
set -euo pipefail
umask 077
app=$(realpath "$1")
base=$(realpath -m "$2")
mkdir "$base"
mkdir "$base"/{home,run,cache,config,data,state,storage}
chmod 1777 "$base/storage"
export TMPDIR="$base/run"
python3 -B scripts/view_profile.py "$base/config"
probe=qa/experience/trash-batch.cpp
options=()
root="$base/data/Trash"
mkdir -p "$root"/{files,info}
printf occupied >"$base/home/b.txt"
mkdir -m 500 "$base/home/blocked"
for record in 3:a 2:b 1:c; do
    name=${record#*:}.txt
    folder=/work/home
    if [[ $name == c.txt ]]; then folder+=/blocked; fi
    printf "original-%s" "$name" >"$root/files/$name"
    printf '[Trash Info]\nPath=%s/%s\nDeletionDate=2025-01-0%sT10:00:00\n' "$folder" "$name" "${record%:*}" >"$root/info/$name.trashinfo"
done
g++ -shared -fPIC -o "$base/probe.so" "$probe" $(pkg-config --cflags --libs Qt6Quick Qt6Test)
locale=en_US.UTF-8
if [[ ${3:-en} == ru ]]; then locale=ru_RU.UTF-8; fi
timeout 90 bwrap --die-with-parent --unshare-all --new-session --cap-drop ALL --ro-bind /usr /usr --ro-bind-try /var/cache/fontconfig /var/cache/fontconfig \
    --symlink usr/lib /lib --symlink usr/lib /lib64 --ro-bind /etc /etc --proc /proc --dev /dev \
    --ro-bind "$app" /app --ro-bind "$(dirname "$app")/hics-fm-preview" /hics-fm-preview \
    --ro-bind "$base/probe.so" /probe.so --bind "$base" /work \
    --bind "$base/storage" /var/tmp --bind "$base/storage" /tmp --chdir /work/home \
    /usr/bin/env -i HOME=/work/home XDG_STATE_HOME=/work/state \
    XDG_CACHE_HOME=/work/cache XDG_CONFIG_HOME=/work/config XDG_DATA_HOME=/work/data XDG_RUNTIME_DIR=/work/run TMPDIR=/work/run \
    QT_FORCE_STDERR_LOGGING=1 HICS_FM_UI_LANGUAGE="${3:-en}" PATH=/usr/bin LANG="$locale" QT_QPA_PLATFORM=offscreen QT_QUICK_BACKEND=software LD_PRELOAD=/probe.so "${options[@]}" /app \
    >"$base/preview.log" 2>&1 || { tail -30 "$base/preview.log" >&2; exit 1; }
if grep -E 'hics-fm-qml:|Ambiguous shortcut' "$base/preview.log" >&2; then
    exit 1
fi
grep "^PASS trash batch" "$base/preview.log"
python3 -B - "$base" <<'VERIFY'
import sys
from pathlib import Path
base = Path(sys.argv[1])
home = base / 'home'
files = {str(f.relative_to(home)): f.read_bytes() for f in home.rglob('*') if f.is_file()}
if files != {'a.txt': b'original-a.txt', 'b.txt': b'occupied', 'b (restored).txt': b'original-b.txt',
             'blocked/c.txt': b'original-c.txt'}:
    raise SystemExit(f'Unexpected restore output {files!r}')
for directory in ('info', 'files'):
    if any((base/'data/Trash'/directory).iterdir()):
        raise SystemExit('Residual trash entries')
VERIFY
