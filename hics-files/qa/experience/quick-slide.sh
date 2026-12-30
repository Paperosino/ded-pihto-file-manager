#!/usr/bin/env bash
# H16. APP OUT LANGUAGE mixed|broken
set -euo pipefail
umask 077
app=$(realpath "$1")
base=$(realpath -m "$2")
mkdir "$base"
mkdir "$base"/{home,run,cache,config,data,state,storage}
chmod 1777 "$base/storage"
export TMPDIR="$base/run"
python3 -B scripts/view_profile.py "$base/config"
probe=qa/experience/quick-slide.cpp
options=()
python3 - "$base/home" "$4" <<'PYIMG'
from PIL import Image
from pathlib import Path
import sys, zipfile
home=Path(sys.argv[1])
(home/'folder').mkdir()
with zipfile.ZipFile(home/'b.zip','w') as archive:
    archive.writestr('entry','test')
(home/'c.png').write_bytes(bytes.fromhex('89504e470d0a1a0a'))
if sys.argv[2]=='mixed':
    for name,color in [('a.JPEG','red'),('d.png','blue'),('e.bmp','green')]:
        Image.new("RGB",(300,200),color).save(home/name)
else:
    for n in range(70):
        (home/f'd{n}.txt').write_text('not a picture')
    (home/'a.jpg').write_bytes(bytes.fromhex('ffd8ff'))
PYIMG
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
    SLIDE_MODE="$4" QT_FORCE_STDERR_LOGGING=1 HICS_FM_UI_LANGUAGE="${3:-en}" PATH=/usr/bin LANG="$locale" QT_QPA_PLATFORM=offscreen QT_QUICK_BACKEND=software LD_PRELOAD=/probe.so "${options[@]}" /app \
    >"$base/preview.log" 2>&1 || { tail -30 "$base/preview.log" >&2; exit 1; }
if grep -E 'hics-fm-qml:|Ambiguous shortcut' "$base/preview.log" >&2; then
    exit 1
fi
grep "^PASS quick slide" "$base/preview.log"
