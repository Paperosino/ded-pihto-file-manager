#!/usr/bin/env bash
# H20. APP OUT LANGUAGE
set -euo pipefail
umask 077
app=$(realpath "$1")
base=$(realpath -m "$2")
mkdir "$base"
mkdir "$base"/{home,run,cache,config,data,state,storage}
chmod 1777 "$base/storage"
export TMPDIR="$base/run"
python3 -B scripts/view_profile.py "$base/config"
probe=qa/experience/preset-undo.cpp
options=()
cat >>"$base/config/hics-fm/config.toml" <<'CONFIG'
[ops]
rename_presets = [{name="First", future=7, spec={mode="Pattern",pattern="original-{nn}",scope="Name"}}]
CONFIG
printf a >"$base/home/a.txt"
printf b >"$base/home/b.txt"
g++ -shared -fPIC -o "$base/probe.so" "$probe" $(pkg-config --cflags --libs Qt6Quick Qt6Test)
locale=en_US.UTF-8
if [[ ${3:-en} == ru ]]; then locale=ru_RU.UTF-8; fi
for mode in restore restart race failure update copy; do
timeout 90 bwrap --die-with-parent --unshare-all --new-session --cap-drop ALL --ro-bind /usr /usr --ro-bind-try /var/cache/fontconfig /var/cache/fontconfig \
    --symlink usr/lib /lib --symlink usr/lib /lib64 --ro-bind /etc /etc --proc /proc --dev /dev \
    --ro-bind "$app" /app --ro-bind "$(dirname "$app")/hics-fm-preview" /hics-fm-preview \
    --ro-bind "$base/probe.so" /probe.so --bind "$base" /work \
    --bind "$base/storage" /var/tmp --bind "$base/storage" /tmp --chdir /work/home \
    /usr/bin/env -i HOME=/work/home XDG_STATE_HOME=/work/state \
    XDG_CACHE_HOME=/work/cache XDG_CONFIG_HOME=/work/config XDG_DATA_HOME=/work/data XDG_RUNTIME_DIR=/work/run TMPDIR=/work/run \
    PRESET_MODE="$mode" QT_FORCE_STDERR_LOGGING=1 HICS_FM_UI_LANGUAGE="${3:-en}" PATH=/usr/bin LANG="$locale" QT_QPA_PLATFORM=offscreen QT_QUICK_BACKEND=software LD_PRELOAD=/probe.so "${options[@]}" /app \
    >"$base/$mode.log" 2>&1 || { tail -30 "$base/$mode.log" >&2; exit 1; }
if grep -E 'hics-fm-qml:|Ambiguous shortcut' "$base/$mode.log" >&2; then
    exit 1
fi
grep "^PASS preset undo $mode" "$base/$mode.log"
python3 -B - "$base" "$mode" <<'PYTEST'
import sys,tomllib
from pathlib import Path
root,mode=Path(sys.argv[1]),sys.argv[2]
rows=tomllib.loads((root/'config/hics-fm/config.toml').read_text())['ops']['rename_presets']
if mode=='copy':
    if len(rows)!=2 or rows[1]['name']!='First (2)' or rows[1]['spec']['pattern']!='copy-{nn}':
        raise SystemExit('wrong independent copy')
    rows=rows[:1]
expect={'copy':'draft-{nn}','race':'new-{nn}','failure':'new-{nn}','update':'draft-{nn}'}.get(mode,'original-{nn}')
if len(rows)!=1 or rows[0]['name']!='First' or rows[0]['spec']['pattern']!=expect:
    raise SystemExit('wrong saved settings')
if mode in ('restore','restart') and rows[0].get('future')!=7:
    raise SystemExit('lost additional metadata')
if {p.name:p.read_bytes() for p in (root/'home').iterdir()}!={'a.txt':b'a','b.txt':b'b'}:
    raise SystemExit('unexpected rename')
PYTEST
done
