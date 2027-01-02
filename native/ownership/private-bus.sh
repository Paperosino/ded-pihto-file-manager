#!/usr/bin/env bash
set -euo pipefail
ulimit -c 0
export QT_FORCE_STDERR_LOGGING=1
[[ $EUID != 0 && ${TMPDIR:-} == /var/tmp/* ]]
root=$(mktemp -d "$TMPDIR/bus-XXXXXX")
trap 'rm -f "$root/config"; rmdir "$root"' EXIT
cat >"$root/config" <<XML
<busconfig>
  <type>session</type><listen>unix:tmpdir=$root</listen>
  <auth>EXTERNAL</auth>
  <policy context="default">
    <allow own="org.freedesktop.PolicyKit1"/>
    <allow send_destination="*"/><allow receive_sender="*"/>
  </policy>
</busconfig>
XML
dbus-run-session --config-file="$root/config" -- "$1"
