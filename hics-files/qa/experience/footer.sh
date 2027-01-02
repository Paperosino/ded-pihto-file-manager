#!/usr/bin/env bash
# F07: compare the same view at two font resolutions.
set -euo pipefail
umask 077
app=$(realpath "$1")
base=$(realpath -m "$2")
mkdir "$base"
mkdir "$base"/{home,run,cache,config,data,state,storage}
chmod 1777 "$base/storage"
export TMPDIR="$base/run"
python3 -B scripts/view_profile.py "$base/config"
if [[ $3 == boxes ]]; then printf "\n[view]\nselection_boxes = true\n" >> "$base/config/hics-fm/config.toml"; fi
case "$4" in 100|125|150) echo -e "\n[a11y]\nui_scale = $4" >> "$base/config/hics-fm/config.toml" ;; *) exit 2 ;; esac
probe=qa/experience/footer.cpp
options=()
case "$3" in
names-exfat|names-smbnetfs|names-unknown|names-paste)
    mkdir "$base/out"
    printf original >"$base/payload"
    if [[ $3 == names-paste ]]; then printf new >"$base/home/fresh"; else printf new >"$base/home/sample"; fi
    cc -Wall -Wextra -Werror qa/interaction/casefs.c -o "$base/fs" $(pkg-config --cflags --libs fuse3)
    (cd "$base"; exec ./fs -s -f -o "subtype=${3#names-}" out) &
    pid=$!
    cleanup(){
        if mountpoint -q "$base/out"; then fusermount3 -u "$base/out"; fi
        if kill -0 "$pid" 2>/dev/null; then kill "$pid"; fi
        wait "$pid" || true
    }
    trap cleanup EXIT
    timeout 6 bash -c 'until mountpoint -q "$1"; do sleep .05; done' _ "$base/out"
    test "$base/out/sample" -ef "$base/out/Sample"
    ;;
esac
if [[ $3 == context-edit || $3 == context-default ]]; then mkdir "$base/home/folder"; fi
if [[ $3 == builder-edit ]]; then
    plugins="$base/data/hics-fm/plugins"
    mkdir -p "$plugins"/{directory,invalid}
    cat > "$plugins/directory/plugin.toml" <<'MANIFEST'
[plugin]
id="test.directory"
name="Test directory"
version="1.2"
author="QA"
api_version="1.0"
abi=1
permissions=["spawn:dirname","read:path"]
[[action]]
id="parent"
title="Parent"
mime=["text/*"]
schemes=["file"]
program="dirname"
argv=[{selection="path"}]
MANIFEST
    sed s/test.directory/test.invalid/ "$plugins/directory/plugin.toml" >"$plugins/invalid/plugin.toml"
    printf invalid >"$plugins/invalid/plugin.sig"
    printf "Plain text sample A.\n" >"$base/home/A \"name\".txt"
    printf "Plain text sample B.\n" >"$base/home/B two.txt"
elif [[ $3 == ux-split* ]]; then
    for side in Incoming Archive; do
        folder="$base/home/Long project name 2026/$side"
        mkdir -p "$folder"
        printf data > "$folder/Отчёт-январь-2026-$side.pdf"
    done
elif [[ $3 == pair ]]; then
    for side in home right; do mkdir -p "$base/$side/same/100% A" "$base/$side/return"; done
    mkdir -p "$base/home/missing/leaf" "$base/home/blocked" "$base/home/skip" "$base/outside"
    touch "$base/right/blocked"
elif [[ $3 == names-copy ]]; then
    mkdir "$base/out"
    printf test >"$base/home/NUL.txt"
elif [[ $3 == names-add ]]; then
    printf README >"$base/home/README"
    python3 -B - "$base/home/archive.zip" <<'ZIP'
from sys import argv
from zipfile import ZipFile
with ZipFile(argv[1], "x") as archive:
    archive.writestr("Readme/child", "nested")
    archive.writestr("README (2)", "reserved")
ZIP
    cp "$base/home/archive.zip" "$base/archive-before"
elif [[ $3 == names ]]; then
    for name in Readme README "a:b" NUL.txt plain; do printf "%s" "$name" >"$base/home/$name"; done
elif [[ $3 == sortkeys ]]; then
    magick -size 12x12 xc:green "$base/home/image.png"
    for name in z a b; do printf text > "$base/home/$name.txt"; done
    touch -d @100 "$base/home/image.png"
    touch -d @200 "$base/home/"{a,b}.txt
    touch -d @300 "$base/home/z.txt"
elif [[ $3 == ux-copy* ]]; then
    mkdir "$base/empty"
    for n in {1..11}; do printf 'payload %d' "$n" > "$base/home/file$n"; done
elif [[ $3 == ux-full ]]; then
    touch "$base/home/$(printf "Очень-длинное-имя-%.0s" {1..6})конец.tar.gz"
elif [[ $3 == ux-address ]]; then
    printf sentinel >"$base/home/Музыка 100% #1.txt"
elif [[ $3 == ux-path ]]; then
    mkdir "$base/home/Музыка"
elif [[ $3 == ux-removal ]]; then
    for i in {01..11}; do printf original > "$base/home/file$i.txt"; done
elif [[ $3 == ux-icons ]]; then
    mkdir "$base/home/album"
    printf 'plain text\n' > "$base/home/note.txt"
    printf '%%PDF-1.6\n' > "$base/home/paper.pdf"
    ln -s note.txt "$base/home/shortcut"
    magick -size 320x140 xc:lime "$base/home/photo.png"
    theme="$base/data/icons/UXFixture"
    mkdir -p "$theme/64x64/mimetypes"
    printf '[Icon Theme]\nName=UXFixture\nDirectories=64x64/mimetypes\n[64x64/mimetypes]\nSize=64\nType=Fixed\nContext=MimeTypes\n' > "$theme/index.theme"
    magick -size 64x64 xc:cyan "$theme/64x64/mimetypes/text-plain.png"
elif [[ $3 == ux-gallery* ]]; then
    mkdir "$base/home/album"
    touch "$base/home/album/nested.png"
    for n in {001..145}; do touch "$base/home/a$n.txt"; done
    if [[ $3 == ux-gallery ]]; then
        magick -size 320x140 gradient:orange-purple "$base/home/z1.png"
        magick -size 140x320 xc:red "$base/home/z2.png"
    elif [[ $3 == ux-gallery-broken ]]; then
        printf '\211PNG\r\n\032\n\000\000\000\015IHDR\000' > "$base/home/z1.png"
    fi
elif [[ $3 == ux-views* ]]; then
    for i in 2 3; do touch "$base/home/Длинное одинаковое начало документа для проверки различимости версии-$i-очень-длинный-общий-хвост-документа.tar.gz"; done
elif [[ $3 == ux-grid* ]]; then
    for i in 2 3; do
        touch "$base/home/Отчёт-январь-2026-версия-$i.pdf" "$base/home/Проект 100% 👩‍💻-версия-$i-итоговый-архив.tar.gz" "$base/home/تقرير-2026-$i-ملف-طويل-جداً.txt"
    done
elif [[ $3 == compact-grid ]]; then
    trap 'find "$base/home" -maxdepth 1 -type f -name "item-?????.txt" -empty -delete' EXIT
    python3 -B - "$base/home" <<'PYGRID'
from pathlib import Path
import sys
home = Path(sys.argv[1])
for index in range(100000):
    (home / f"item-{index:05}.txt").touch(exist_ok=False)
PYGRID
elif [[ $3 == caption ]]; then
    mkdir "$base/home/folder"
    magick -size 731x219 gradient:orange-purple "$base/home/very-long-name-$(printf "a%.0s" {1..120}).png"
    printf unreadable > "$base/home/broken.png"
    printf text > "$base/home/note.txt"
elif [[ $3 == project-* ]]; then
    for name in set.01.NEF set.01.jpg set.01.XmP set.01.txt SET.01.cr2 other.jpg other.jpeg; do printf "%s" "$name" >"$base/home/$name"; done
    if [[ $3 == project-limit ]]; then
        python3 -B -c 'from pathlib import Path
import sys
for i in range(9992):
    (Path(sys.argv[1]) / f"extra-{i}").touch()' "$base/home"
    fi
    mkdir "$base/home/set.01.dng"
    ln -s set.01.NEF "$base/home/set.01.raw"
    sha256sum "$base/home/"*.{NEF,jpg,XmP,txt,cr2,jpeg,raw} >"$base/originals.sha"
elif [[ $3 == timeline ]]; then
    ffmpeg -nostdin -loglevel error -f lavfi -i color=red:s=480x270:d=3 \
        -f lavfi -i color=lime:s=480x270:d=3 -f lavfi -i color=blue:s=480x270:d=3 \
        -filter_complex "[0:v][1:v][2:v]concat=n=3:v=1:a=0" -c:v mpeg4 -g 50 -threads 1 "$base/home/test.mp4"
    ln -s test.mp4 "$base/linked.mp4"
elif [[ $3 == photos ]]; then
    magick -size 2800x1400 xc:red "$base/home/a.png"
    magick -size 1600x3000 xc:green "BMP3:$base/home/b.bmp"
    mkdir "$base/tools"
    mkfifo "$base/tools/events"
    g++ -std=c++17 -shared -fPIC qa/ux-preview/decoder.cpp -o "$base/tools/delay.so" $(pkg-config --cflags --libs Qt6Gui)
    cp "$(dirname "$app")/hics-fm-preview" "$base/tools/decoder"
    cat > "$base/launch" <<'LAUNCH'
#!/usr/bin/bash
set -eu
if [[ ${1:-} == --photo-region && $(/usr/bin/stat -Lc %s /proc/self/fd/0) == 14400054 ]]; then
    export LD_PRELOAD=/usr/local/delay.so
    exec /usr/local/decoder "$@" 2>/usr/local/events
fi
exec /usr/local/decoder "$@"
LAUNCH
    chmod 700 "$base/launch"
    magick -size 2000x2000 xc:blue "$base/home/c.png"
    sha256sum "$base"/home/* >"$base/photos.sha"
elif [[ $3 == image-private ]]; then
    python3 -B qa/experience/image-privacy.py "$base/home" setup
    sha256sum "$base/home/portrait.jpg" >"$base/originals.sha"
elif [[ $3 == images || $3 == image-one ]]; then
    magick -size 640x320 xc:red "$base/home/a.png"
    if [[ $3 == images ]]; then magick -size 320x640 xc:blue "$base/home/b-$(printf '%120s' '' | tr ' ' w).jpg"; fi
    sha256sum "$base"/home/* >"$base/originals.sha"
elif [[ $3 == art ]]; then
    mkdir "$base/home/album"
    magick -size 160x90 gradient:orange-purple "$base/home/album/image.png"
elif [[ $3 == rules ]]; then
    touch "$base/home/fresh.txt" "$base/home/old.txt" "$base/home/tool"
    truncate -s 100M "$base/home/big" "$base/home/all.pdf"
    truncate -s 104857599 "$base/home/small"
    chmod 755 "$base/home/tool" "$base/home/all.pdf"
    touch -d "60 days ago" "$base/home/old.txt" "$base/home/all.pdf"
    ln -s missing "$base/home/broken"
elif [[ $3 == thumbs ]]; then
    magick -size 96x96 gradient:orange-purple "$base/home/image.png"
elif [[ $3 == aes-* ]]; then
    python3 -B qa/experience/aes-tree.py "$base" setup
elif [[ $3 == unpack-* ]]; then
    python3 -B qa/experience/batch-extract.py "$base" setup
    if [[ $3 == unpack-invalid ]]; then printf 'not a zip' >"$base/home/zzz.zip"; fi
    sha256sum "$base"/home/* >"$base/unpack.sha"
elif [[ $3 == zip-* ]]; then
    mkdir "$base/data/applications"
    cat >"$base/data/applications/fixture.desktop" <<'DESKTOP'
[Desktop Entry]
Type=Application
Name=Fixture Editor
Exec=/usr/bin/python3 /work/editor.py %f
MimeType=text/plain;
DESKTOP
    printf '[Default Applications]\ntext/plain=fixture.desktop;\n[Added Associations]\ntext/plain=fixture.desktop;\n' >"$base/config/mimeapps.list"
    python3 - "$base" "$3" <<'FIXTURE'
import sys,zipfile,pathlib
base=pathlib.Path(sys.argv[1])
for path,text in [('home/sample.zip','original'),('rival.zip','another archive')]:
    with zipfile.ZipFile(base/path,'w') as archive:
        archive.writestr('note.txt',text)
if sys.argv[2]=='zip-conflict':
    (base/'conflict').touch()
FIXTURE
    cat > "$base/editor.py" <<'EDITOR'
from pathlib import Path
import sys
path=Path(sys.argv[1])
assert path.name=='note.txt' and path.read_bytes()==b'original'
tmp=path.with_suffix('.save')
tmp.write_bytes(b'edited text')
tmp.replace(path)
if Path('/work/conflict').exists():
    Path('/work/rival.zip').replace('/work/home/sample.zip')
Path('/work/edited').touch()
EDITOR
elif [[ $3 == sizes ]]; then
    mkdir "$base/home/folder"
    truncate -s 987654 "$base/home/folder/nested"
    touch "$base/home/zero"
    printf abcd >"$base/home/four"
elif [[ $3 == qt-* ]]; then
    : # fixture is created by qt-desktop.sh
elif [[ $3 != center && $3 != empty && $3 != names-* ]]; then
for n in {001..080}; do echo abc >"$base/home/file$n"; done
fi
g++ -shared -fPIC -o "$base/probe.so" "$probe" $(pkg-config --cflags --libs Qt6Quick Qt6Test)
modes=("$3")
if [[ $3 == ux-density ]]; then modes+=(ux-density-restart); fi
if [[ $3 == ux-density-legacy || $3 == ux-density-device ]]; then printf "compact_rows=true\n" >> "$base/config/hics-fm/config.toml"; fi
if [[ $3 == photos ]]; then modes+=(photos-restart); fi
if [[ $3 == center ]]; then modes+=(center-restart); fi
if [[ $3 == transfer ]]; then modes+=(transfer-restart); fi
if [[ $3 == sortkeys ]]; then modes+=(sortkeys-restart); fi
if [[ $3 == caption ]]; then modes+=(caption-restart); fi
mounts=()
if [[ $3 == window-profiles-live ]]; then
    mounts+=(--ro-bind "${HICS_FM_QMLTERM_ROOT:?}/QMLTermWidget" /imports/QMLTermWidget)
    options+=(QML_IMPORT_PATH=/imports SHELL=/usr/bin/bash)
fi
if [[ $3 == timeline ]]; then
    mounts+=(--ro-bind "$(dirname "$app")/hics-fm-media" /hics-fm-media)
fi
if [[ $3 == photos ]]; then
    mounts+=(--ro-bind "$base/tools" /usr/local --ro-bind "$base/launch" /hics-fm-preview)
fi
if [[ $3 == document ]]; then
    source qa/experience/qt-desktop.sh
    g++ -shared -fPIC -o "$base/pig-copy.so" qa/experience/pig-copy.cpp $(pkg-config --cflags --libs Qt6Widgets)
    mounts+=(--ro-bind "${HICS_QA_PIG_STUMP:?}" /pig-stump --ro-bind "${HICS_QA_QT_RUNTIME:?}" /qt)
    options+=(LD_LIBRARY_PATH=/qt/lib QT_QPA_PLATFORM_PLUGIN_PATH=/qt/plugins/platforms)
fi
if [[ $3 == qt-weston || $3 == qt-labwc ]]; then source qa/experience/qt-desktop.sh; fi
if [[ $3 == art ]]; then
    modes+=(art-restart art-reset)
    mounts+=(--ro-bind "$base/home/album" /work/home/album)
fi
if [[ $3 == rules ]]; then modes+=(rules-restart); fi
if [[ $3 == purpose ]]; then modes+=(purpose-restart); fi
if [[ $3 == thumbs ]]; then modes+=(thumbs-restart); fi
if [[ $3 == widths ]]; then modes+=(widths-restart); fi
if [[ $3 == builder-edit ]]; then modes+=(builder-restart); fi
if [[ $3 == window-profiles ]]; then modes+=(window-profiles-restart window-profiles-import window-profiles-import-restart); fi
if [[ $3 == context-edit ]]; then modes+=(context-restart); fi
if [[ $3 == toolbar-preset ]]; then modes+=(toolbar-preset-restart); fi
if [[ $3 == toolbar-move ]]; then modes+=(toolbar-move-restart); fi
if [[ $3 == toolbar-nav ]]; then modes+=(toolbar-nav-restart); fi
if [[ $3 == toolbar-edit ]]; then modes+=(toolbar-restart); fi
lang=ru_RU.UTF-8
if [[ $3 == rtl-toolbar || $3 == ux-grid-rtl || $3 == ux-views-rtl ]]; then lang=ar_EG.UTF-8; fi
for mode in "${modes[@]}"; do
log="$base/preview.log"
if [[ $mode == art-reset ]]; then log="$base/reset.log"; fi
if [[ $mode == *-restart ]]; then log="$base/restart.log"; fi
if [[ $mode == window-profiles-import ]]; then
    for dir in config state data cache; do
        mv "$base/$dir" "$base/original-$dir"
        mkdir "$base/$dir"
    done
    python3 -B scripts/view_profile.py "$base/config"
    cp "$base/original-config/hics-fm/window-profile.json" "$base/config/hics-fm/"
fi
if [[ $mode == window-profiles-import* ]]; then log="$base/$mode.log"; fi
timeout 90 bwrap 9>&- --die-with-parent --unshare-all --new-session --ro-bind /usr /usr --ro-bind-try /var/cache/fontconfig /var/cache/fontconfig \
    --symlink usr/lib /lib --symlink usr/lib /lib64 --ro-bind /etc /etc --proc /proc --dev /dev \
    --ro-bind "$app" /app --ro-bind "$(dirname "$app")/hics-fm-preview" /hics-fm-preview \
    --ro-bind "$base/probe.so" /probe.so --bind "$base" /work --bind "$base/home" /work/alias \
    --bind "$base/storage" /var/tmp --bind "$base/storage" /tmp "${mounts[@]}" --chdir /work/home \
    /usr/bin/env -i HOME=/work/home XDG_STATE_HOME=/work/state \
    XDG_CACHE_HOME=/work/cache XDG_CONFIG_HOME=/work/config XDG_DATA_HOME=/work/data XDG_RUNTIME_DIR=/work/run TMPDIR=/work/run \
    PATH=/usr/bin LANG="$lang" FOOTER_SCALE="$4" FOOTER_MODE="$mode" QT_QPA_PLATFORM=offscreen QT_QUICK_BACKEND=software LD_PRELOAD=/probe.so "${options[@]}" /app \
    >"$log" 2>&1 || { tail -30 "$log" >&2; exit 1; }
if grep -E 'hics-fm-qml:|Ambiguous shortcut' "$log" >&2; then
    exit 1
fi
grep "^PASS footer" "$log"
done
if [[ $3 == ux-copy-same ]]; then
    python3 -B - "$base/home" <<'PYTEST'
from collections import Counter
from pathlib import Path
import sys
home = Path(sys.argv[1])
expected = {f"file{i}": f"payload {i}".encode() for i in range(1, 12)}
files = {p.name: p.read_bytes() for p in home.iterdir() if p.is_file()}
if not expected.items() <= files.items() or Counter(files.values()) != Counter(list(expected.values()) * 2):
    raise SystemExit("Incorrect originals or copies")
PYTEST
fi
if [[ $3 == ux-copy ]]; then
    for n in {1..11}; do cmp "$base/home/file$n" "$base/empty/file$n"; done
fi
if [[ $3 == images || $3 == image-one ]]; then
    sha256sum -c "$base/originals.sha"
    if [[ $3 == images ]]; then
        pdftoppm -scale-to 128 "$base/home/result.pdf" "$base/page"
        python3 -B - "$base" <<'PY'
from pathlib import Path
import sys
from PIL import Image

pages = sorted(Path(sys.argv[1]).glob("page-*.ppm"))
if len(pages) != 2:
    raise SystemExit("Expected two PDF pages")
for index, page in enumerate(pages):
    with Image.open(page) as image:
        red, _, blue = image.getpixel((image.width // 2, image.height // 2))
        if (image.width < image.height) != (index == 0):
            raise SystemExit("Wrong page orientation")
        if not (blue > 240 and red < 10 if index == 0 else red > 240 and blue < 10):
            raise SystemExit("Wrong page order")
print("PASS PDF blue portrait before red landscape")
PY
    fi
fi
if [[ $3 == photos ]]; then sha256sum -c "$base/photos.sha"; fi
if [[ $3 == project-* ]]; then
    sha256sum -c "$base/originals.sha"
    test -L "$base/home/set.01.raw" && test -d "$base/home/set.01.dng"
fi

if [[ $3 == zip-* ]]; then
    python3 - "$base/home" "$3" <<'VERIFY'
import sys,zipfile,pathlib
home=pathlib.Path(sys.argv[1])
conflict=sys.argv[2]=='zip-conflict'
with zipfile.ZipFile(home/'sample.zip') as archive:
    assert archive.read('note.txt')==(b'another archive' if conflict else b'edited text')
if conflict:
    assert (home/'note.txt').read_bytes()==b'edited text'
else:
    assert not (home/'note.txt').exists()
assert not (home/'sample.zip.part').exists()
print("PASS ZIP disk postconditions")
VERIFY
fi
if [[ $3 == unpack-* ]]; then
    sha256sum -c "$base/unpack.sha"
    python3 -B qa/experience/batch-extract.py "$base" "$3"
fi
if [[ $3 == aes-* ]]; then
    python3 -B qa/experience/aes-tree.py "$base" "$3"
fi
if [[ $3 == image-private ]]; then
    sha256sum -c "$base/originals.sha"
    python3 -B qa/experience/image-privacy.py "$base/home" verify
fi
