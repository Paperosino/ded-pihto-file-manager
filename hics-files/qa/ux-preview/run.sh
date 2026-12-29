#!/usr/bin/env bash
# REQ-UX-003. The integration coordinator owns qa.lock.
set -euo pipefail
umask 077
app=$(realpath -e -- "$1")
worker=$(dirname "$app")/hics-fm-preview
[[ -x $app && -x $worker ]] || { echo "need APP and sibling hics-fm-preview" >&2; exit 2; }
case "$(findmnt -n -T "$(dirname -- "$2")" -o FSTYPE)" in
    ""|tmpfs|ramfs) echo "need disk output parent" >&2; exit 2 ;;
esac
mkdir -- "$2"
out=$(realpath -e -- "$2")
mkdir "$out"/{build,original}
export TMPDIR="$out/build"
cd "$(dirname "$0")/../.."
python3 -B qa/ux-preview/fixtures.py "$out/original"
g++ -std=c++17 -shared -fPIC qa/ux-preview/decoder.cpp -o "$out/build/delay.so" $(pkg-config --cflags --libs Qt6Gui)
g++ -std=c++17 -shared -fPIC qa/ux-preview/probe.cpp -o "$out/build/probe.so" $(pkg-config --cflags --libs Qt6Quick Qt6Test)
cat > "$out/build/launch" <<'EOF'
#!/usr/bin/bash
set -eu
# Neither thumbnail work nor the second image may take the delay.
if [[ ${1:-} == --preview-max-pixels && $(/usr/bin/stat -Lc %s /proc/self/fd/0) == 230454 ]]; then
    export LD_PRELOAD=/usr/local/delay.so
    exec /usr/local/ux003-full "$@" 2>/usr/local/events
fi
exec /usr/local/decoder "$@"
EOF
chmod 700 "$out/build/launch"
sha256sum "$app" "$worker" "$out/build/"{launch,delay.so,probe.so} "$out/original/"*.bmp > "$out/inputs.sha256"
for mode in control escape mouse; do
    root="$out/$mode"
    mkdir -p "$root"/{home,run,storage,config,state,data,cache,tools}
    chmod 1777 "$root/storage"
    python3 -B scripts/view_profile.py "$root/config"
    cp "$out/original/"*.bmp "$root/home/"
    cp "$worker" "$root/tools/decoder"
    ln "$root/tools/decoder" "$root/tools/ux003-full"
    cp "$out/build/delay.so" "$root/tools/"
    mkfifo "$root/tools/events"
    timeout 25 bwrap --die-with-parent --unshare-all --new-session --ro-bind /usr /usr \
        --symlink usr/lib /lib --symlink usr/lib /lib64 --ro-bind /etc /etc --proc /proc --dev /dev \
        --ro-bind "$root/tools" /usr/local --ro-bind "$out/build/launch" /hics-fm-preview \
        --ro-bind "$app" /app --ro-bind "$out/build/probe.so" /probe.so --bind "$root" /work \
        --bind "$root/storage" /var/tmp --bind "$root/storage" /tmp --chdir /work/home \
        /usr/bin/env -i HOME=/work/home XDG_STATE_HOME=/work/state XDG_CACHE_HOME=/work/cache \
        XDG_CONFIG_HOME=/work/config XDG_DATA_HOME=/work/data XDG_RUNTIME_DIR=/work/run TMPDIR=/work/run \
        PATH=/usr/bin LANG=en_US.UTF-8 QT_QPA_PLATFORM=offscreen QT_QUICK_BACKEND=software \
        UX_ROUTE="$mode" LD_PRELOAD=/probe.so /app 9>&- > "$root/probe.log" 2>&1 ||
        { tail -30 "$root/probe.log" >&2; exit 1; }
    cmp "$worker" "$root/tools/decoder"
    cmp "$out/build/delay.so" "$root/tools/delay.so"
    for file in a b; do cmp "$out/original/$file.bmp" "$root/home/$file.bmp"; done
    if grep -E 'hics-fm-qml:|Ambiguous shortcut' "$root/probe.log" >&2; then exit 1; fi
    python3 -B qa/ux-preview/check.py "$root"
done
sha256sum --quiet -c "$out/inputs.sha256"
echo 'PASS UX003 QuickView control escape mouse worker-exit next-frame'
