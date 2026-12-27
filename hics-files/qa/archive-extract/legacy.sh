#!/usr/bin/env bash
set -euo pipefail
binary=$(realpath "$1")
d=$(realpath -m "$2")
umask 077
mkdir "$d"
mkdir "$d"/{home,run,config,data,state,storage}
chmod 1777 "$d/storage"
python3 -B scripts/view_profile.py "$d/config"
g++ -shared -fPIC -o "$d/probe.so" qa/archive-extract/probe.cpp $(pkg-config --cflags --libs Qt6Quick Qt6Test)
printf 'archive payload' > "$d/item"
(cd "$d" && printf 'qxzkmpv\nqxzkmpv\n' | 7z a -tzip -mem=ZipCrypto -p home/bundle.zip item >/dev/null)
# Keep an encrypted entry and two ordinary entries in the same container.
python3 -B - "$d" <<'ZIP'
from pathlib import Path
import sys
import zipfile
root = Path(sys.argv[1])
with zipfile.ZipFile(root / "home/bundle.zip", "a") as archive:
    for name, method in [("plain", zipfile.ZIP_DEFLATED), ("stored", zipfile.ZIP_STORED)]:
        data = bytes(range(251)) * 300 + name.encode()
        (root / name).write_bytes(data)
        archive.writestr(name, data, compress_type=method)
ZIP
# Observe only the decoder launch, without recording arguments or environment.
cat > "$d/observe" <<'SH'
#!/usr/bin/bash
for arg in "$@"; do
    if [[ $arg == --internal-hics-archive-snapshot ]]; then
        if [[ ${@: -2:1} == "$arg" && ( ${@: -1} == zip-index || ${@: -1} == zip-legacy ) ]]; then
            echo "${@: -1}" >>/work/decoder-launch
            continue
        fi
        [[ ${@: -4:1} == deflate && ${@: -3:1} =~ ^[0-9]+$ && ${@: -2:1} =~ ^[0-9]+$ && ${@: -1} == 75305 ]] || exit 78
        echo deflate >>/work/decoder-launch
    fi
done
exec /real-bwrap "$@"
SH
chmod 700 "$d/observe"
timeout 45 bwrap --die-with-parent --unshare-all --new-session --ro-bind /usr /usr \
    --symlink usr/lib /lib --symlink usr/lib /lib64 --ro-bind /etc /etc --proc /proc --dev /dev --dir /tmp \
    --ro-bind /usr/bin/bwrap /real-bwrap --ro-bind "$d/observe" /usr/bin/bwrap \
    --ro-bind "$binary" /app --bind "$d" /work --bind "$d/storage" /var/tmp --chdir /work/home \
    /usr/bin/env -i HOME=/work/home CASE=legacy D=/work XDG_STATE_HOME=/work/state \
    XDG_CONFIG_HOME=/work/config XDG_DATA_HOME=/work/data XDG_RUNTIME_DIR=/work/run TMPDIR=/work/run \
    PATH=/usr/bin LANG=ru_RU.UTF-8 QT_QPA_PLATFORM=offscreen QT_QUICK_BACKEND=software LD_PRELOAD=/work/probe.so /app >"$d/application.log" 2>&1
cmp "$d/item" "$d/home/bundle/item"
cmp "$d/plain" "$d/home/bundle/plain"
cmp "$d/stored" "$d/home/bundle/stored"
grep -qx zip-index "$d/decoder-launch"
grep -qx zip-legacy "$d/decoder-launch"
grep -qx deflate "$d/decoder-launch"
test -s "$d/challenge.png"
test -s "$d/retry.png"
test -s "$d/masked.png"
python3 -B - "$d" <<'CHECK'
import sys
from pathlib import Path
root = Path(sys.argv[1])
for path in root.rglob("*"):
    if path == root / "probe.so" or path.is_symlink() or not path.is_file():
        continue
    data = path.read_bytes()
    if any(secret.encode(enc) in data for secret in ("kzvwx", "qxzkmpv")
           for enc in ("utf8", "utf-16le", "utf-16be")):
        sys.exit("password retained in application output")
CHECK
echo "PASS weak ZIP warning, unpublished retry, verified payload"
