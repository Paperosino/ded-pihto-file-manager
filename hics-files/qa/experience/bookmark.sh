#!/usr/bin/env bash
# F14: pin, edit, duplicate protection and restart.
set -euo pipefail
umask 077
app=$(realpath "$1")
base=$(realpath -m "$2")
mkdir "$base"
mkdir "$base"/{home,run,cache,config,data,state,storage}
chmod 1777 "$base/storage"
export TMPDIR="$base/run"
python3 -B scripts/view_profile.py "$base/config"
probe=qa/experience/bookmark.cpp
cat > "$base/config/hics-fm/bookmarks.toml" <<'MARKS'
version=1
[[bookmark]]
id="absent"
uri="file:///work/missing"
label="Offline"
order=10
MARKS
g++ -shared -fPIC -o "$base/probe.so" "$probe" $(pkg-config --cflags --libs Qt6Quick Qt6Test)
phases=(edit restart readonly limit)
if [[ ${3:-} == repair ]]; then
    phases=(repair-path repair-bind repair-foreign repair-return)
    cp "$base/config/hics-fm/bookmarks.toml" "$base/initial"
fi
if [[ ${3:-} == pin ]]; then
    phases=(pin recheck)
    mkdir "$base/home/local"
    echo sentinel > "$base/home/local/keep"
fi
if [[ ${3:-} == missing ]]; then
    phases=(missing)
    echo 'XDG_DOCUMENTS_DIR="$HOME/Documents"' > "$base/config/user-dirs.dirs"
    cat >> "$base/config/hics-fm/bookmarks.toml" <<'EXTRA'
[[bookmark]]
id="other"
uri="file:///work/away"
label="Other disk"
order=20
EXTRA
fi
if [[ ${3:-} == reorder ]]; then
    phases=(reorder)
    for id in alpha beta gamma; do
        mkdir "$base/home/$id"
        cat >> "$base/config/hics-fm/bookmarks.toml" <<MARK
[[bookmark]]
id="$id"
uri="file:///work/home/$id"
label="$id"
section="Work"
order=$(case $id in alpha) echo 20;; beta) echo 30;; gamma) echo 40;; esac)
MARK
    done
fi
if [[ ${3:-} == review ]]; then
    phases=(review)
    mkdir "$base/config/gtk-3.0" "$base/home"/{first,second}
    printf '%s\n' 'file:///work/home/first First' 'sftp://user:secret@example.com/private Private' > "$base/config/gtk-3.0/bookmarks"
    echo '<xbel><bookmark href="file:///work/home/first"/><bookmark href="file:///work/home/second"><title>Second</title></bookmark></xbel>' > "$base/data/user-places.xbel"
fi
if [[ ${3:-} == matches ]]; then
    phases=(matches-enter matches-tab matches-click matches-change matches-kinds)
    python3 -B - "$base" <<'MATCH'
import sys
from pathlib import Path
from urllib.parse import quote
import os
base = Path(sys.argv[1])
tagged = base/"home"/"tagged"
tagged.touch()
os.setxattr(tagged, "user.xdg.tags", b"ArchiveCategory")
with (base/"config/hics-fm/bookmarks.toml").open("a") as out:
    for i, (key, path, title) in enumerate([
        ("path", "Фото/part", "Иное"),
        ("prefix", "archive", "Фотоархив"),
        ("one", "Family/Pics", "Фото"),
        ("two", "Office/Pics", "Фото"),
        ("offline", "lost", "Фотоальбом")], 2):
        if key != "offline":
            (base/"home"/path).mkdir(parents=True)
        out.write(f'\n[[bookmark]]\nid="{key}"\nuri="file:///work/home/{quote(path)}"\nlabel="{title}"\norder={i*10}\n')
MATCH
fi
if [[ ${3:-} == anchor ]]; then
    phases=(anchor)
    python3 -B - "$base" <<'ANCHOR'
from pathlib import Path
import sys
base = Path(sys.argv[1])
with (base/"config/hics-fm/bookmarks.toml").open("a") as out:
    for i in range(1,100):
        (base/"home"/f"target{i}").mkdir()
        out.write(f'\n[[bookmark]]\nid="mark{i}"\nlabel="Target {i}"\nuri="file:///work/home/target{i}"\norder={10+i}\n')
ANCHOR
fi
if [[ ${3:-} == groups ]]; then
    phases=(groups restore-groups)
    mkdir "$base/home/local"
    cat >> "$base/config/hics-fm/bookmarks.toml" <<'MARK'
section="Other"
[[bookmark]]
id="server"
uri="smb://offline.invalid/share"
label="Server"
section="Team"
order=20
[[bookmark]]
id="local"
uri="file:///work/home/local"
label="Local"
section="Team"
order=30
MARK
    cat > "$base/config/hics-fm/searches.toml" <<'SEARCH'
[[search]]
id="a"
name="Query"
scope="subtree:/work/home"
query="needle"
icon="custom"
show_in_places=true
SEARCH
fi
for phase in "${phases[@]}"; do
    if [[ $phase == restore-groups ]]; then
        mv "$base/config/hics-fm/bookmarks.toml" "$base/original.toml"
    fi
    config=/work/config
    if [[ $phase == matches-* ]]; then
        cp -R "$base/config" "$base/config-$phase"
        config=/work/config-$phase
    fi
    if [[ $phase == limit ]]; then
        python3 -B - "$base/config/hics-fm/bookmarks.toml" <<'FILL'
from pathlib import Path
import sys
with Path(sys.argv[1]).open("a") as out:
    for i in range(3, 500):
        out.write(f'\n[[bookmark]]\nid="extra-{i}"\nlabel="Extra {i}"\nuri="file:///work/offline-{i}"\norder={i*10+10}\n')
FILL
        cp "$base/config/hics-fm/bookmarks.toml" "$base/limit.before"
    fi
    if [[ $phase == readonly ]]; then
        chmod 400 "$base/config/hics-fm/bookmarks.lock" "$base/config/hics-fm/bookmarks.toml"
    fi
driver=()
if [[ $phase == repair-* ]]; then
    if [[ $phase == repair-bind ]]; then
        cp "$base/initial" "$base/config/hics-fm/bookmarks.toml"
    fi
    device=$(findmnt -no SOURCE -T "$base")
    device=${device%%\[*}
    [[ $device =~ ^/dev/[a-zA-Z0-9._-]+$ ]] || exit 77
    uuid=original
    if [[ $phase == repair-foreign ]]; then uuid=replacement; fi
    # Only ordinary files inside bubblewrap's private /dev. No block device access.
    driver=(/usr/bin/bash -ec 'mkdir -p /dev/disk/by-uuid
        touch "$1"
        ln -s "../../${1##*/}" "/dev/disk/by-uuid/$2"
        shift 2
        exec "$@"' fixture "$device" "$uuid")
fi
timeout 90 bwrap --die-with-parent --unshare-all --new-session --ro-bind /usr /usr --ro-bind-try /var/cache/fontconfig /var/cache/fontconfig \
    --symlink usr/lib /lib --symlink usr/lib /lib64 --ro-bind /etc /etc --proc /proc --dev /dev \
    --ro-bind "$app" /app --ro-bind "$(dirname "$app")/hics-fm-preview" /hics-fm-preview \
    --ro-bind "$base/probe.so" /probe.so --bind "$base" /work \
    --bind "$base/storage" /var/tmp --bind "$base/storage" /tmp --chdir /work/home \
    "${driver[@]}" /usr/bin/env -i HOME=/work/home XDG_STATE_HOME=/work/state \
    XDG_CACHE_HOME=/work/cache XDG_CONFIG_HOME="$config" XDG_DATA_HOME=/work/data XDG_RUNTIME_DIR=/work/run TMPDIR=/work/run \
    PATH=/usr/bin LANG=ru_RU.UTF-8 QT_QPA_PLATFORM=offscreen QT_QUICK_BACKEND=software LD_PRELOAD=/probe.so BOOKMARK_PHASE="$phase" /app \
    >"$base/$phase.log" 2>&1 || { tail -30 "$base/$phase.log" >&2; exit 1; }
if grep -E 'hics-fm-qml:|Ambiguous shortcut' "$base/$phase.log" >&2; then
    exit 1
fi
grep "^PASS bookmarks" "$base/$phase.log"
if [[ $phase == repair-* ]]; then
    python3 - "$phase" "$base/config/hics-fm/bookmarks.toml" <<'CHECK'
import sys, tomllib
with open(sys.argv[2],"rb") as f:
    row, = tomllib.load(f)["bookmark"]
assert (row["id"],row["label"],row["order"],row["uri"]) == ("absent","Offline",10,"file:///work/home")
if sys.argv[1]=="repair-path":
    assert "volume_uuid" not in row
else:
    assert row["volume_uuid"]=="original" and row["volume_point"]=="file:///work"
CHECK
    continue
fi
if [[ $phase == groups ]]; then
    cmp "$base/config/hics-fm/"{bookmarks,bookmark-groups}.toml
    continue
fi
if [[ $phase == restore-groups ]]; then
    python3 -B - "$base" <<'CHECK'
from pathlib import Path
import sys, tomllib
base = Path(sys.argv[1])
def ordered(path):
    rows = sorted(tomllib.loads(path.read_text())["bookmark"], key=lambda r: r["order"])
    return [(r["section"], r["label"], r["uri"]) for r in rows]
if ordered(base/"original.toml") != ordered(base/"config/hics-fm/bookmarks.toml"):
    raise SystemExit("lost group, order or URI")
CHECK
    continue
fi
if [[ $phase == matches-* || $phase == anchor ]]; then continue; fi
if [[ $phase == review ]]; then
    python3 -B - "$base/config/hics-fm/bookmarks.toml" <<'VERIFY'
import sys, tomllib
with open(sys.argv[1],"rb") as f:
    rows = tomllib.load(f)["bookmark"]
if [(x["label"],x["uri"]) for x in rows] != [("Offline","file:///work/missing"),("Changed","file:///work/home/first")]:
    raise SystemExit("lost edit or wrong undo")
VERIFY
    continue
fi
if [[ $phase == reorder ]]; then
    python3 -B - "$base/config/hics-fm/bookmarks.toml" <<'ORDER'
import sys, tomllib
with open(sys.argv[1], "rb") as f:
    rows = tomllib.load(f)["bookmark"]
rows.sort(key=lambda row: (row["order"], row["id"]))
if len({r["order"] for r in rows}) != 4:
    raise SystemExit("duplicate order")
if [(x["id"], x.get("section","")) for x in rows] != [
    ("absent",""), ("beta","Work"), ("gamma","Work"), ("alpha","Work")]:
    raise SystemExit("wrong saved order or group")
ORDER
    continue
fi
if [[ $phase == missing ]]; then
    grep -q '^id="absent"' "$base/config/hics-fm/bookmarks.toml"
    if grep -q 'file:///work/away' "$base/config/hics-fm/bookmarks.toml"; then exit 1; fi
    continue
fi
if [[ $phase == pin || $phase == recheck ]]; then
    python3 -B - "$base" <<'PINS'
import sys, tomllib
from pathlib import Path
base = Path(sys.argv[1])
rows = tomllib.loads((base/"config/hics-fm/bookmarks.toml").read_text())["bookmark"]
expected = [("Offline","file:///work/missing",""),
            ("local","file:///work/home/local","recent"),
            ("Remote","sftp://offline.invalid/dir","devices"),
            ("Share","smb://offline.invalid/share","recent"),
            ("Other","sftp://offline.invalid/dir","places")]
actual = [(r["label"],r["uri"],r.get("pin_slot","")) for r in rows]
if actual != expected:
    raise SystemExit(repr(actual))
if (base/"home/local/keep").read_text() != "sentinel\n" or len(list((base/"home").iterdir())) != 1:
    raise SystemExit("pin changed the file tree")
PINS
    continue
fi
if [[ $phase == readonly ]]; then
    grep -F "cause=PermissionDenied" "$base/$phase.log"
    chmod 600 "$base/config/hics-fm/bookmarks.lock" "$base/config/hics-fm/bookmarks.toml"
fi
if [[ $phase == limit ]]; then
    cmp "$base/limit.before" "$base/config/hics-fm/bookmarks.toml"
    continue
fi
python3 -B - "$base/config/hics-fm/bookmarks.toml" <<'PYTHON'
import sys
import tomllib
from pathlib import Path
rows = tomllib.loads(Path(sys.argv[1]).read_text())["bookmark"]
expected = [("Offline", "file:///work/missing", ""),
            ("Personal", "file:///work/home", ""),
            ("Project", "file:///work/home", "Work")]
if [(r["label"], r["uri"], r.get("section", "")) for r in rows] != expected:
    raise SystemExit("unexpected stored bindings")
if len(set(r["id"] for r in rows)) != 3:
    raise SystemExit("duplicate identity")
PYTHON
done
