#!/usr/bin/env bash
set -euo pipefail
umask 077
ulimit -c 0
case ${3:-en} in
    en) locale=en_US.UTF-8 ;;
    ru) locale=ru_RU.UTF-8 ;;
    *) exit 2 ;;
esac
[[ ( $# == 2 || $# == 3 ) && $(findmnt -no FSTYPE -T "$(dirname "$2")") =~ ^(btrfs|ext4)$ ]] || exit 2
app=$(realpath -e "$1")
mkdir -- "$2"
out=$(realpath -e "$2")
work="$out/profile"
mkdir -p "$work"/{home,run,config,state,cache,data,storage}
chmod 1777 "$work/storage"
export TMPDIR="$work/run"
python3 -B scripts/view_profile.py "$work/config"
printf 'untouched\n' >"$work/home/neighbor"
mkdir -p "$work/data/applications"
cat > "$work/data/applications/edit-fixture.desktop" <<'DESKTOP'
[Desktop Entry]
Type=Application
Name=Document fixture
Exec=/work/editor %f
MimeType=text/plain;
DESKTOP
printf '[Default Applications]\ntext/plain=edit-fixture.desktop;\n' >"$work/config/mimeapps.list"
cat >"$work/editor" <<'EDITOR'
#!/usr/bin/bash
set -eu
[[ $1 == /work/state/working-copies/edit-*/private.txt ]]
printf '%s\n' "$1" >> /work/launches
EDITOR
chmod +x "$work/editor"
g++ -std=c++20 -Wall -Wextra -Werror -shared -fPIC -o "$out/probe.so" qa/experience/document.cpp \
    $(pkg-config --cflags --libs Qt6Quick Qt6Test)
timeout -k 3 110 bwrap --die-with-parent --unshare-all --new-session --cap-drop ALL \
    --ro-bind /usr /usr --ro-bind-try /var/cache/fontconfig /var/cache/fontconfig \
    --symlink usr/lib /lib --symlink usr/lib /lib64 --ro-bind /etc /etc --proc /proc --dev /dev \
    --ro-bind "$app" /app --ro-bind "$out/probe.so" /probe.so --bind "$work" /work \
    --ro-bind "$PWD/scripts" /scripts --ro-bind "$PWD/qa/experience/document.py" /fixture.py \
    --bind "$work/storage" /var/tmp --bind "$work/storage" /tmp --chdir /work/home \
    /usr/bin/env -i HOME=/work/home XDG_STATE_HOME=/work/state XDG_CACHE_HOME=/work/cache \
    XDG_CONFIG_HOME=/work/config XDG_DATA_HOME=/work/data XDG_RUNTIME_DIR=/work/run \
    TMPDIR=/work/run PATH=/usr/bin LANG="$locale" QT_QPA_PLATFORM=offscreen \
    QT_QUICK_BACKEND=software PYTHONPATH=/scripts dbus-run-session -- python3 -B /fixture.py
echo 'PASS E10 DAVS working copy'
