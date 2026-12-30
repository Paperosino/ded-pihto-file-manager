#!/usr/bin/env bash
# REQ-KBD-131 / NAV-108. APP CLI SFTP_ACCEPTANCE fresh-OUT
set -euo pipefail
umask 077
app=$(realpath -e "$1")
cli=$(realpath -e "$2")
peer=$(realpath -e "$3")
base=$(realpath -m "$4")
mkdir "$base"
export TMPDIR="$base"
g++ -std=c++20 -Wall -Wextra -Werror -shared -fPIC -o "$base/probe.so" qa/keyboard/sftp-address.cpp \
    $(pkg-config --cflags --libs Qt6Quick Qt6Test Qt6DBus)
for route in address cli; do
    dir="$base/$route"
    mkdir -p "$dir"/{home,run,cache,config,data,state,storage/dpfm/peer/.ssh}
    touch "$dir/home/local" "$dir/storage/dpfm/peer/.sftp-test"
    python3 -B scripts/view_profile.py "$dir/config"
    log="$base/$route.log"
    # The Rust example invokes its GUI callback by relative path. Supply our
    # adapter in an empty private cwd, with no checkout or smoke suite mounted.
    timeout 85 bwrap --die-with-parent --unshare-all --new-session --cap-drop ALL \
        --ro-bind /usr /usr --ro-bind-try /var/cache/fontconfig /var/cache/fontconfig \
        --symlink usr/lib /lib --symlink usr/lib /lib64 --symlink usr/bin /bin \
        --ro-bind /etc /etc --proc /proc --dev /dev \
        --ro-bind "$app" /debug/hics-fm-app --ro-bind "$cli" /cli --ro-bind "$peer" /peer \
        --ro-bind "$base/probe.so" /probe.so --bind "$dir" /work \
        --bind "$dir/storage" /var/tmp --bind "$dir/storage" /tmp \
        --ro-bind "$PWD/qa/keyboard/sftp-address.py" /callback/scripts/batch-rename-smoke.py \
        --chdir /callback /usr/bin/env -i HOME=/var/tmp/dpfm/peer ROUTE="$route" \
        XDG_STATE_HOME=/work/state XDG_CACHE_HOME=/work/cache XDG_CONFIG_HOME=/work/config \
        XDG_DATA_HOME=/var/tmp/dpfm/peer/data XDG_RUNTIME_DIR=/work/run TMPDIR=/work/run \
        PATH=/usr/bin LANG=en_US.UTF-8 QT_QPA_PLATFORM=offscreen QT_QUICK_BACKEND=software \
        HICS_ISOLATED_SFTP=1 HICS_SFTP_LANG=en HICS_SFTP_GUI_CASE=/work CARGO_TARGET_DIR=/ \
        dbus-run-session -- ssh-agent -a $'/var/tmp/dpfm/peer/agent-\xff.sock' /peer \
        >"$log" 2>&1 || { tail -30 "$log" >&2; exit 1; }
    grep -Ex "verified $route sftp://127[.]0[.]0[.]1:[0-9]+/docs/ read me[.]txt 81920 286720" "$log"
    echo "PASS keyboard SFTP $route"
done
