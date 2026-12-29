#!/usr/bin/env bash
# REQ-KBD-001. The coordinator holds qa.lock.
set -euo pipefail
umask 077
[[ $# == 2 || ( $# == 3 && $3 == manage ) ]] || exit 2
mode=${3:-apply}
app=$(realpath -e "$1")
root=$(realpath -m "$2")
case "$(findmnt -n -T "$(dirname "$root")" -o FSTYPE)" in
    ""|tmpfs|ramfs) echo "need disk-backed output parent" >&2; exit 1 ;;
esac
mkdir "$root" "$root"/{home,run,cache,config,data,state,storage}
chmod 1777 "$root/storage"
export TMPDIR="$root/run"
python3 -B scripts/view_profile.py "$root/config"
cat >> "$root/config/hics-fm/config.toml" <<'PRESETS'

[ops]
rename_presets = [
    { name = "First", spec = { mode = "Pattern", pattern = "other-{nn}", scope = "Name" } },
    { name = "Sequence", spec = { mode = "Numbering", start = 4, step = 2, padding = 1, reverse = false, scope = "Name" } }
]
PRESETS
printf '%s' cedar > "$root/home/a.txt"
printf '%s' maple > "$root/home/b.txt"
touch -t 202501011200 "$root/home/"*.txt
g++ -std=c++17 -shared -fPIC -o "$root/probe.so" qa/keyboard/batch-presets.cpp \
    $(pkg-config --cflags --libs Qt6Quick Qt6Test)
sha256sum "$app" "$root/probe.so" > "$root/inputs.sha256"
timeout -k 5 90 bwrap --die-with-parent --unshare-all --new-session --cap-drop ALL \
    --ro-bind /usr /usr --ro-bind-try /var/cache/fontconfig /var/cache/fontconfig \
    --symlink usr/lib /lib --symlink usr/lib /lib64 --ro-bind /etc /etc --proc /proc --dev /dev \
    --ro-bind "$app" /app --ro-bind "$root/probe.so" /probe.so --bind "$root" /work \
    --bind "$root/storage" /var/tmp --bind "$root/storage" /tmp --chdir /work/home \
    /usr/bin/env -i HOME=/work/home XDG_STATE_HOME=/work/state XDG_CACHE_HOME=/work/cache \
    XDG_CONFIG_HOME=/work/config XDG_DATA_HOME=/work/data XDG_RUNTIME_DIR=/work/run TMPDIR=/work/run \
    PATH=/usr/bin LANG=en_US.UTF-8 HICS_FM_UI_LANGUAGE=en QT_QPA_PLATFORM=offscreen \
    QT_QUICK_BACKEND=software PRESET_CASE="$mode" LD_PRELOAD=/probe.so /app 9>&- \
    > "$root/probe.log" 2>&1 || { tail -30 "$root/probe.log" >&2; exit 1; }
if grep -E 'hics-fm-qml:|Ambiguous shortcut|ReferenceError:|TypeError:' "$root/probe.log" >&2; then
    exit 1
fi
marker="PASS batch-presets applied"
if [[ $mode == manage ]]; then
    marker="PASS batch-presets manage cut paste save delete reload focus"
fi
[[ $(grep -Fxc "$marker" "$root/probe.log") == 1 ]]
python3 -B - "$root" "$mode" <<'VERIFY'
import sys
from pathlib import Path

root = Path(sys.argv[1])
home = root / "home"
manage = sys.argv[2] == "manage"
expected = {"08.txt": b"cedar", "05.txt": b"maple"}
if manage:
    import tomllib
    expected = {"a.txt": b"cedar", "b.txt": b"maple"}
    config = tomllib.loads((root / "config/hics-fm/config.toml").read_text())
    presets = config["ops"]["rename_presets"]
    if [p["name"] for p in presets] != ["First", "edited"]:
        raise SystemExit("wrong preset removed")
    if presets[0]["spec"] != {"mode": "Pattern", "pattern": "other-{nn}", "scope": "Name"}:
        raise SystemExit("unrelated preset changed")
    saved = {"mode": "Numbering", "start": 5, "step": 2, "padding": 1, "reverse": False, "scope": "Name"}
    if not saved.items() <= presets[1]["spec"].items():
        raise SystemExit("saved numbering changed")
if {p.name for p in home.iterdir()} != expected.keys():
    raise SystemExit("unexpected directory after Apply")
for name, data in expected.items():
    path = home / name
    if path.is_symlink() or not path.is_file() or path.read_bytes() != data:
        raise SystemExit("wrong file: " + name)
if manage:
    print("PASS keyboard batch-presets manage cut paste save delete reload focus and disk")
else:
    print("PASS keyboard batch-presets sequence start step padding reverse apply")
VERIFY
