#!/usr/bin/env bash
# REQ-A11Y-042. Qt diagnostic for the 42-file Russian profile.
set -euo pipefail
umask 077
app=$(realpath "$1")
base=$(realpath -m "$2")
mkdir "$base"
export TMPDIR="$base"
qt=$(pkg-config --variable=includedir Qt6Gui)
version=$(pkg-config --modversion Qt6Gui)
g++ -shared -fPIC -o "$base/probe.so" qa/keyboard/arrival.cpp \
    -I"$qt/QtGui/$version" -I"$qt/QtGui/$version/QtGui" \
    -I"$qt/QtCore/$version" -I"$qt/QtCore/$version/QtCore" \
    $(pkg-config --cflags --libs Qt6Quick Qt6Test)
fixture="$base/fixture"
mkdir -p "$fixture"/{home,run,cache,config,data,state,storage,dest}
chmod 1777 "$fixture/storage"
python3 -B scripts/view_profile.py "$fixture/config"
printf '%s\n' '{"version":1,"global":{"mode":"details","sortField":0,"sortDescending":false},"views":{}}' >"$fixture/config/hics-fm/views.json"
HOME="$fixture/home" XDG_DATA_HOME="$fixture/data" python3 -B - <<'PY'
import os
from datetime import datetime, timedelta
from pathlib import Path
from io import BytesIO
from zipfile import ZipFile

home = Path.home()
docs, dest = home / "Documents", home / "tmp"
trash = Path(os.getenv("XDG_DATA_HOME") or home / ".local/share") / "Trash"
files, info = trash / "files", trash / "info"
for folder in (docs, dest, files, info):
    folder.mkdir(mode=0o700, parents=True, exist_ok=True)
    if folder.is_symlink() or any(folder.iterdir()):
        raise SystemExit(f"Нужен пустой каталог: {folder}")

report = docs / "Отчёт.docx"
def document(padding):
    data = BytesIO()
    with ZipFile(data, "w") as z:
        z.writestr("[Content_Types].xml", '<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types"><Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/><Override PartName="/word/document.xml" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.document.main+xml"/></Types>')
        z.writestr("_rels/.rels", '<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument" Target="word/document.xml"/></Relationships>')
        z.writestr("word/document.xml", '<w:document xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main"><w:body><w:p/></w:body></w:document>' + ' ' * padding)
    return data.getvalue()

report.write_bytes(document(1_234_567 - len(document(0))))
assert report.stat().st_size == 1_234_567
now = datetime.now()
stamp = (now - timedelta(days=1)).timestamp()
os.utime(report, (stamp, stamp))
for n in range(1, 42):
    (docs / f"Тест-{n:02}.txt").write_text(f"{n}\n")
for name in ("control-a.txt", "control-b.txt"):
    (files / name).write_text(name)
    (info / (name + ".trashinfo")).write_text(
        f"[Trash Info]\nPath={(home / name).as_uri()[7:]}\nDeletionDate={now:%Y-%m-%dT%H:%M:%S}\n")
PY
timeout 60 bwrap --die-with-parent --unshare-all --new-session --ro-bind /usr /usr \
    --symlink usr/lib /lib --symlink usr/lib /lib64 --ro-bind /etc /etc --proc /proc --dev /dev \
    --ro-bind "$app" /app --ro-bind "$base/probe.so" /probe.so --bind "$fixture" /work \
    --bind "$fixture/storage" /var/tmp --bind "$fixture/storage" /tmp --chdir /work/home \
    /usr/bin/env -i HOME=/work/home QT_ACCESSIBILITY=1 XDG_STATE_HOME=/work/state \
    XDG_CACHE_HOME=/work/cache XDG_CONFIG_HOME=/work/config XDG_DATA_HOME=/work/data XDG_RUNTIME_DIR=/work/run TMPDIR=/work/run \
    PATH=/usr/bin LANG=ru_RU.UTF-8 HICS_FM_UI_LANGUAGE=ru QT_QPA_PLATFORM=offscreen QT_QUICK_BACKEND=software LD_PRELOAD=/probe.so /app \
    >"$base/probe.log" 2>&1 || { tail -30 "$base/probe.log" >&2; exit 1; }
grep -x 'PASS Qt arrival, first item, coalescing and selection' "$base/probe.log"
