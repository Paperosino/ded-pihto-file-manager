#!/usr/bin/env bash
set -euo pipefail
umask 077
app=$(realpath -e "$1")
cli=$(realpath -e "${3:-$(dirname "$app")/hics-fm}")
mkdir -- "$2"
out=$(realpath -e "$2")
work="$out/profile"
mkdir -p "$work"/{home,run,config,state/hics-fm,cache,data,storage}
chmod 1777 "$work/storage"
export TMPDIR="$work/run"
python3 -B scripts/view_profile.py "$work/config"
printf 'untouched\n' >"$work/home/neighbor"
cp "$work/home/neighbor" "$out/neighbor.before"
journal="$work/state/hics-fm/undo.jsonl"
id=01D39ZY06FGSCTVN4T2V9PKHFZ
cat >"$journal" <<'JSON'
{"v":1,"op":"01D39ZY06FGSCTVN4T2V9PKHFZ","ts":"2026-11-27T00:00:00.000Z","k":"op.begin","kind":"mkdir","source":null,"target":"file:///work/home/requested"}
{"v":1,"op":"01D39ZY06FGSCTVN4T2V9PKHFY","ts":"2026-11-27T00:00:01.000Z","k":"op.begin","kind":"mkdir","source":null,"target":"file:///work/home/other"}
JSON
cp "$journal" "$out/journal.before"
g++ -shared -fPIC -o "$out/probe.so" qa/keyboard/recovery-keys.cpp $(pkg-config --cflags --libs Qt6Quick Qt6Test)
timeout -k 3 60 bwrap --die-with-parent --unshare-all --new-session --cap-drop ALL \
    --ro-bind /usr /usr --ro-bind-try /var/cache/fontconfig /var/cache/fontconfig \
    --symlink usr/lib /lib --symlink usr/lib /lib64 --ro-bind /etc /etc --proc /proc --dev /dev \
    --ro-bind "$app" /app --ro-bind "$cli" /hics-fm --ro-bind "$out/probe.so" /probe.so \
    --bind "$work" /work --bind "$work/storage" /var/tmp --bind "$work/storage" /tmp --chdir /work/home \
    /usr/bin/env -i HOME=/work/home OP_ID="$id" XDG_STATE_HOME=/work/state \
    XDG_CACHE_HOME=/work/cache XDG_CONFIG_HOME=/work/config XDG_DATA_HOME=/work/data \
    XDG_RUNTIME_DIR=/work/run TMPDIR=/work/run PATH=/usr/bin LANG=en_US.UTF-8 \
    QT_QPA_PLATFORM=offscreen QT_QUICK_BACKEND=software /usr/bin/bash -euc '
        /hics-fm --journal --json >/work/before.json
        LD_PRELOAD=/probe.so /app
        /hics-fm --journal --json >/work/after.json
    ' >"$out/probe.log" 2>&1 || { tail -30 "$out/probe.log" >&2; exit 1; }
[[ $(grep -Fxc "journal keyboard op_id=$id" "$out/probe.log") == 1 ]]
if grep -E 'hics-fm-qml:|Ambiguous shortcut' "$out/probe.log" >&2; then exit 1; fi
cmp "$out/journal.before" "$journal"
cmp "$out/neighbor.before" "$work/home/neighbor"
cmp "$work/before.json" "$work/after.json"
test -s "$work/journal.png"
python3 -B qa/keyboard/recovery-keys.py "$work"
echo "PASS keyboard journal op_id=$id unchanged after Escape"
