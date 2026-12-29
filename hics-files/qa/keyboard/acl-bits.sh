#!/usr/bin/env bash
# REQ-KBD-001. Same disk-backed Qt session as qa/permissions-progress/run.sh.
set -euo pipefail
umask 077
cd "$(dirname "$0")/../.."
app=$(realpath -e "$1")
out=$(realpath -m "$2")
case "$(findmnt -no FSTYPE -T "$(dirname "$out")")" in tmpfs|ramfs|"") exit 1 ;; esac
mkdir "$out"
export TMPDIR="$out"
mkdir "$out"/{home,run,config,data,cache,state}
python3 -B scripts/view_profile.py "$out/config"
g++ -std=c++20 -shared -fPIC -Wall -Wextra -Werror -o "$out/probe.so" \
    qa/keyboard/acl-bits.cpp $(pkg-config --cflags --libs Qt6Quick Qt6Test)
cd "$out/home"
printf 'ACL keyboard probe\n' >fixture
subject=42424
if [[ $(id -u) == "$subject" ]]; then subject=42425; fi
setfacl -n --set="u::rw-,u:$subject:rwx,g::r--,m::r-x,o::---" fixture
identity=$(stat -c '%d:%i:%u:%g' fixture)
verify() {
    local mask=$1 mode=$2
    test ! -L fixture && test -f fixture || return 1
    test "$(stat -c '%d:%i:%u:%g:%a' fixture)" = "$identity:$mode"
    cmp fixture <(printf 'ACL keyboard probe\n')
    getfacl -cnE fixture >"$out/$3.acl"
    diff -u <(printf 'user::rw-\nuser:%s:rwx\ngroup::r--\nmask::%s\nother::---\n\n' \
        "$subject" "$mask") "$out/$3.acl"
    LC_ALL=C getfacl -cne fixture >"$out/$3.effective"
    grep -Eq "^user:$subject:rwx[[:space:]]+#effective:$mask$" "$out/$3.effective"
}
verify r-x 650 initial
for stage in edit reopen; do
    log="$out/$stage.log"
    timeout -k 3 65 env -i HOME="$PWD" XDG_CONFIG_HOME="$out/config" XDG_CACHE_HOME="$out/cache" \
        XDG_DATA_HOME="$out/data" XDG_STATE_HOME="$out/state" XDG_RUNTIME_DIR="$out/run" TMPDIR="$out/run" \
        PATH=/usr/bin LANG=en_US.UTF-8 QT_QPA_PLATFORM=offscreen QT_QUICK_BACKEND=software \
        ACL_STAGE="$stage" dbus-run-session -- env LD_PRELOAD="$out/probe.so" "$app" \
        >"$log" 2>&1 || { code=$?; tail -40 "$log" >&2; exit "$code"; }
    if grep -E 'hics-fm-qml:|Ambiguous shortcut|Binding loop' "$log" >&2 ||
        [[ $(grep -Fxc "PASS ACL keys $stage" "$log") != 1 ]]; then
        tail -40 "$log" >&2
        exit 1
    fi
    verify -w- 620 "$stage"
    printf 'PASS ACL keys %s and disk mask\n' "$stage"
done
