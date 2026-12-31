#!/usr/bin/env bash
# F09/G09. Two launches sharing a disposable profile.
set -euo pipefail
umask 077
[[ $# == 2 && -f $1 && -x $1 ]] || { echo "usage: $0 APP NEW_OUTPUT" >&2; exit 2; }
app=$(realpath -e "$1")
if [[ -n ${HICS_SSHFS_PACKAGE:-} && ${TAB_PRIVATE_MOUNT:-0} != 1 ]]; then
    exec env TAB_PRIVATE_MOUNT=1 unshare --user --map-current-user --keep-caps --mount --propagation private bash "$0" "$@"
fi
case "$(findmnt -n -T "$(dirname -- "$2")" -o FSTYPE)" in
    ""|tmpfs|ramfs) echo "need a disk-backed parent" >&2; exit 1 ;;
esac
mkdir -- "$2"
out=$(realpath -e "$2")
mkdir -p "$out"/{home,run,cache,config,data,state,storage}
for name in 'Мои фото' Ёж 50% %20 '#' 😀 A/common/Фото B/common/Фото gvfs/sftp:host=offline; do
    mkdir -p "$out/home/$name"
    printf '%s' "$name" >"$out/home/$name/marker"
done
mkdir "$out/home/slow"
touch "$out/home/slow/child.txt"
gcc -shared -fPIC qa/listing-cancel/hold.c -o "$out/hold.so" -ldl
chmod 1777 "$out/storage"
export TMPDIR="$out/run"
python3 -B scripts/view_profile.py "$out/config"
g++ -std=c++20 -shared -fPIC -o "$out/probe.so" qa/experience/tab-labels.cpp \
    $(pkg-config --cflags --libs Qt6Quick Qt6Test)
preload=/probe.so:/work/hold.so
launcher=()
if [[ -n ${HICS_SSHFS_PACKAGE:-} ]]; then
    digest=$(pacman -Sp --print-format '%h' extra/sshfs | tail -1)
    [[ $(sha256sum "$HICS_SSHFS_PACKAGE" | cut -d' ' -f1) == "$digest" ]]
    mkdir "$out/export"
    touch "$out/export/child.txt"
    bsdtar xf "$HICS_SSHFS_PACKAGE" -C "$out" usr/bin/sshfs
    install -m 700 qa/experience/tab-sftp.py "$out/peer"
    preload=/probe.so
    launcher=(setpriv --bounding-set=-all --inh-caps=-all --ambient-caps=-all)
    TAB_FIXTURE="$out" "$out/usr/bin/sshfs" fixture:/export "$out/home/slow" -f \
        -o ro,ssh_command="$out/peer" >"$out/sshfs.log" 2>&1 &
    pid=$!
    cleanup() {
        touch "$out/release"
        if mountpoint -q "$out/home/slow"; then fusermount3 -u "$out/home/slow"; fi
        kill -TERM "$pid" 2>/dev/null || true
        wait "$pid" || true
    }
    trap cleanup EXIT
    timeout 6 bash -c 'until mountpoint -q "$1"; do kill -0 "$2" || exit 1; sleep 0.05; done' _ "$out/home/slow" "$pid"
    [[ $(findmnt -n -T "$out/home/slow" -o FSTYPE) == fuse.sshfs ]]
fi
timeout 105 "${launcher[@]}" bwrap --die-with-parent --unshare-all --new-session --cap-drop ALL \
    --ro-bind /usr /usr --ro-bind-try /var/cache/fontconfig /var/cache/fontconfig \
    --symlink usr/lib /lib --symlink usr/lib /lib64 --ro-bind /etc /etc --proc /proc --dev /dev \
    --ro-bind "$app" /app --ro-bind "$out/probe.so" /probe.so --bind "$out" /work \
    --bind "$out/storage" /var/tmp --bind "$out/storage" /tmp --chdir /work/home \
    /usr/bin/env -i HOME=/work/home XDG_STATE_HOME=/work/state XDG_CACHE_HOME=/work/cache \
    XDG_CONFIG_HOME=/work/config XDG_DATA_HOME=/work/data XDG_RUNTIME_DIR=/work/run \
    TMPDIR=/work/run PATH=/usr/bin LANG=en_US.UTF-8 QT_QPA_PLATFORM=offscreen \
    TAB_PRELOAD="$preload" HICS_FM_DISABLE_IO_URING=1 QT_QUICK_BACKEND=software python3 -B - 9>&- <<'PY'
import json
import os
from pathlib import Path
import subprocess

root = Path("/work")
for phase in ("create", "restore"):
    log = root / (phase + ".log")
    with log.open("xb") as stream:
        result = subprocess.run(["/app"], env=dict(os.environ, LD_PRELOAD=os.environ["TAB_PRELOAD"], SESSION_STEP=phase),
                                stdout=stream, stderr=subprocess.STDOUT, timeout=40)
    text = log.read_text(errors="replace")
    if phase == "create" and text.count("PASS grouped reopen order focus history offline") != 1:
        raise RuntimeError(text[-1300:])
    policy = "PASS pin middle others reopen locked redirect" if phase == "create" else "PASS restored policies redirect"
    if text.count(policy) != 1:
        raise RuntimeError(text[-1300:])
    if result.returncode or text.count("PASS tab labels " + phase) != 1 or any(
            flag in text for flag in ("hics-fm-qml:", "Binding loop", "Ambiguous shortcut")):
        raise RuntimeError(text[-1300:])
    tabs = json.loads((root / "config/hics-fm/views.json").read_text())["paneSession"]["tabs"]
    bits = json.loads((root / "config/hics-fm/views.json").read_text())["paneSession"]["tab_policies"]
    if bits != ([0, 3] if phase == "create" else [0, 0]):
        raise RuntimeError(bits)
    if tabs != [1, ["file:///work/home", "file:///work/home/%2520"]]:
        raise RuntimeError(tabs)
    print(text.strip())
PY
