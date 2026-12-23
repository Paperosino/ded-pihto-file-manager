#!/usr/bin/env bash
# Executed only by dbus-run-session with a private XDG runtime.
set -euo pipefail
[[ "$XDG_RUNTIME_DIR" == "$PWD/run" && ! -e run/doc ]]
/usr/lib/xdg-document-portal &
pid=$!
trap 'kill "$pid" 2>/dev/null || true; wait "$pid" || true' EXIT
gdbus wait --session -t 8 org.freedesktop.portal.Documents
export DOCUMENT_BUS="$DBUS_SESSION_BUS_ADDRESS"
unset DBUS_SESSION_BUS_ADDRESS
dbus-run-session --config-file="$PWD/bus.conf" -- python3 -B "$@"
